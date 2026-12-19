use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use crate::data_node::{DataNode, DataNodeFields};
use crate::document::{Document, DocumentRole};
use crate::document_format::DocumentFormat;
use crate::graph_node::{Graph, GraphNode};
use crate::network::Network;
use crate::node_analysis::generate_translation_nodes;
use crate::network_analysis::generate_translation_networks;
use crate::normal_context::NormalContext;
use crate::normal_meta_context::NormalMetaContext;
use crate::normalization;
use crate::package::Package;
use crate::prelude::*;
use crate::provider::Provider;
use crate::reports::{report_translated_graph, report_translation_nodes, report_translation_initialization, report_translation_networks};
use crate::translation_context::TranslationContext;
use crate::translation_node::TranslationNode;
use crate::basis_graph::BasisGraph;

pub async fn translate<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    source: Document,
    target: Document,
    options: &Options,
    execution_context: Arc<ExecutionContext>,
) -> Result<Arc<RwLock<TranslationContext>>, Errors> {
    log::trace!("In translate");

    let start = Instant::now();
    let stage = execution_context.enter_stage("Initialization");

    let translation_context = init_translation_context(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        source,
        target,
        options,
        execution_context.clone(),
    )
    .await?;

    let elapsed = start.elapsed();
    log::info!("init_translation_context: {:.2?}", elapsed);

    #[cfg(debug_assertions)]
    {
        report_translation_initialization(Arc::clone(&translation_context)).await?;
    }

    stage.finish();

    let start = Instant::now();
    let stage = execution_context.enter_stage("Network translation");

    let translation_networks = generate_translation_networks(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        Arc::clone(&translation_context),
        options,
        &stage,
    )
    .await?;

    {
        let mut lock = write_lock!(translation_context);
        lock.update_translation_networks(translation_networks);
    }

    let elapsed = start.elapsed();
    log::info!("generate_translation_networks: {:.2?}", elapsed);

    stage.finish();

    #[cfg(debug_assertions)]
    {
        report_translation_networks(Arc::clone(&translation_context)).await?;
    }

    let start = Instant::now();
    let stage = execution_context.enter_stage("Node translation");

    let (translation_nodes, translation_node_lookup) =
        generate_translation_nodes(
            Arc::clone(&provider),
            Arc::clone(&reasoner),
            Arc::clone(&translation_context),
            options,
            &stage,
        )
        .await?;

    {
        let mut lock = write_lock!(translation_context);
        lock.update_translation_nodes(
            translation_nodes,
            translation_node_lookup,
        );
    }

    let elapsed = start.elapsed();
    log::info!("generate_translation_nodes: {:.2?}", elapsed);

    #[cfg(debug_assertions)]
    {
        report_translation_nodes(Arc::clone(&translation_context)).await?;
    }

    stage.finish();

    let start = Instant::now();
    let stage = execution_context.enter_stage("Building translated graph");

    let translated = build_translated_graphs(Arc::clone(&translation_context), options)?;

    {
        let mut lock = write_lock!(translation_context);
        lock.update_translated_graphs(translated.clone());
    }

    let elapsed = start.elapsed();
    log::info!("build_translated_graph: {:.2?}", elapsed);

    #[cfg(debug_assertions)]
    {
        report_translated_graph(Arc::clone(&translation_context)).await?;
    }

    stage.finish();

    unimplemented!();

    Ok(translation_context)
}

pub async fn translate_text_to_document<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    source: (String, &Metadata),
    target: (String, &Metadata),
    options: &Options,
    document_format: &DocumentFormat,
    execution_context: Arc<ExecutionContext>,
) -> Result<Document, Errors> {
    log::trace!("In translate_text_to_document");

    let translation_context = translate_text(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        source,
        target,
        options,
        execution_context,
    )
    .await?;

    let translated_document =
        Document::from_translation(Arc::clone(&translation_context), document_format)?;

    Ok(translated_document)
}

pub async fn translate_text<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    source: (String, &Metadata),
    target: (String, &Metadata),
    options: &Options,
    execution_context: Arc<ExecutionContext>,
) -> Result<Arc<RwLock<TranslationContext>>, Errors> {
    log::trace!("In translate_text");

    let source_document = Document::from_string(source.0, source.1)?;

    let start = Instant::now();
    let stage = execution_context.enter_stage("Preinitialization");

    let target_document = {
        match target.1.role {
            DocumentRole::Instance => Document::from_string(target.0, target.1)?,
            DocumentRole::Schema => {
                Document::from_schema_string(
                    Arc::clone(&provider),
                    Arc::clone(&reasoner),
                    target.0,
                    options,
                    target.1,
                    &stage,
                )
                .await?
            }
        }
    };

    stage.finish();
    let elapsed = start.elapsed();
    log::info!("preinitialization: {:.2?}", elapsed);

    let translation_context = translate(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        source_document,
        target_document,
        options,
        execution_context.clone(),
    )
    .await?;

    Ok(translation_context)
}

pub async fn translate_text_to_package<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    source: (String, &Metadata),
    target: (String, &Metadata),
    options: &Options,
    document_format: &DocumentFormat,
    execution_context: Arc<ExecutionContext>,
) -> Result<Package, Errors> {
    log::trace!("In translate_text_to_package");

    let translated_document = translate_text_to_document(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        source,
        target,
        options,
        document_format,
        execution_context,
    )
    .await?;

    Ok(Package {
        documents: vec![translated_document],
    })
}

async fn init_translation_context<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    source: Document,
    target: Document,
    options: &Options,
    execution_context: Arc<ExecutionContext>,
) -> Result<Arc<RwLock<TranslationContext>>, Errors> {
    log::trace!("In init_translation_context");

    let (source, target) = futures::try_join!(
        normalization::normalize(
            Arc::clone(&provider),
            Arc::clone(&reasoner),
            source,
            options,
            execution_context.clone(),
        ),
        normalization::normalize(
            Arc::clone(&provider),
            Arc::clone(&reasoner),
            target,
            options,
            execution_context.clone(),
        )
    )?;

    Ok(Arc::new(RwLock::new(TranslationContext::new(
        source, target,
    ))))
}

fn build_translated_graphs(
    translation_context: Arc<RwLock<TranslationContext>>,
    _options: &Options,
) -> Result<Vec<NormalMetaContext>, Errors> {
    log::trace!("In build_translated_graphs");

    let normalizations = read_lock!(translation_context).target.clone();

    let translations: Vec<NormalMetaContext> = normalizations
        .iter()
        .map(|normalization_context| -> Result<NormalMetaContext, Errors> {
            let basis_graph: Arc<BasisGraph> = {
                let lock = read_lock!(normalization_context);
                lock.basis_graph
                    .as_ref()
                    .ok_or_else(|| {
                        Errors::DeficientNormalizationContextError(
                            "Basis graph not provided in normalization context".to_string()
                        )
                    })?
                    .clone()
            };

            let root = Arc::new(RwLock::new(GraphNode::detached()));

            let mut translated: NormalMetaContext = basis_graph.apply(
                Arc::clone(&normalization_context),
                Arc::clone(&root),
                Some(Arc::clone(&translation_context)),
            )?;

            let root_context = Arc::new(NormalContext {
                id: ID::new(),
                network: Arc::new(Network {
                    id: ID::new(),
                    name: "placeholder".to_string(),
                    description: None,
                }),
                graph_node: Arc::clone(&root),
                data_node: Arc::new(DataNode {
                    id: ID::new(),
                    fields: DataNodeFields::new(),
                    description: "Root node".to_string(),
                }),
                contexts: Vec::new(),
            });

            translated
                .contexts
                .insert(read_lock!(root).id.clone(), root_context.clone());
            translated
                .contexts_lookup
                .insert(read_lock!(root).id.clone(), root_context);

            Ok(translated)
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(translations)
}
