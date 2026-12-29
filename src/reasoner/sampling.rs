use rand::rng;
use rand::seq::SliceRandom;
use std::sync::{Arc, RwLock};

use crate::prelude::*;

pub(super) fn sample_random<T>(mut candidates: Vec<T>, size: usize) -> Vec<T> {
    candidates.shuffle(&mut rng());
    candidates.truncate(size);
    candidates
}

pub(super) async fn sample_most_different<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    group: Vec<Arc<Context>>,
) -> Result<Vec<Arc<Context>>, Errors> {
    let sample_size = {
        let lock = read_lock!(normalization_context);
        lock.context_sample_size
    };

    if group.len() <= sample_size {
        return Ok(group);
    }

    let data: Option<Vec<String>> = group
        .iter()
        .map(|context| {
            context
                .data_node
                .fields
                .iter()
                .map(|(_, value)| value.to_string())
                .find(|value| !value.trim().is_empty())
        })
        .collect();

    let Some(data) = data else {
        return Ok(sample_random(group, sample_size));
    };

    let (embeddings, _metadata) = reasoner.embed(data).await?;
    let n = group.len();

    let unit: Vec<Vec<f32>> = embeddings
        .iter()
        .map(|v| {
            let norm = v
                .iter()
                .map(|x| x * x)
                .sum::<f32>()
                .sqrt()
                .max(f32::EPSILON);
            v.iter().map(|x| x / norm).collect()
        })
        .collect();

    let dot =
        |a: usize, b: usize| -> f32 { unit[a].iter().zip(&unit[b]).map(|(x, y)| x * y).sum() };

    let mut max_sim = vec![f32::NEG_INFINITY; n];
    let mut picked: Vec<usize> = Vec::with_capacity(sample_size);

    let mut next = sample_random((0..n).collect(), n)[0];

    loop {
        picked.push(next);
        if picked.len() == sample_size {
            break;
        }
        for i in 0..n {
            let s = dot(i, next);
            if s > max_sim[i] {
                max_sim[i] = s;
            }
        }
        next = (0..n)
            .filter(|i| !picked.contains(i))
            .min_by(|&a, &b| {
                max_sim[a]
                    .partial_cmp(&max_sim[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("sample_size < group.len() guarantees an unchosen candidate remains");
    }

    Ok(picked.into_iter().map(|i| group[i].clone()).collect())
}
