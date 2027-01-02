use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use rayon::prelude::*;

use crate::basis_network::BasisNetwork;
use crate::graph_node::{Graph, GraphNode};
use crate::normal_context::NormalContext;
use crate::normal_meta_context::NormalMetaContext;
use crate::prelude::*;
use crate::traversal::{Traversal, TraversalKind};
use crate::xslt::Xslt;
use crate::xpath::{Variables, XPath};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BasisGraphMetadata {
    pub prompts: Vec<Hash>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BasisGraphNode {
    pub id: ID,
    pub parent: Option<Arc<RwLock<BasisGraphNode>>>,
    pub basis_network: Arc<BasisNetwork>,
    pub traversal: Option<Traversal>,
    pub children: Vec<Arc<RwLock<BasisGraphNode>>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BasisGraph {
    pub id: ID,
    pub name: Option<String>,
    pub description: Option<String>,
    pub lineage: Lineage,
    pub graph_roots: Vec<Arc<RwLock<BasisGraphNode>>>,
    pub metadata: BasisGraphMetadata,
}

impl BasisGraph {
    pub fn apply(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        parent: Graph,
        translation_context: Option<Arc<RwLock<TranslationContext>>>,
    ) -> Result<NormalMetaContext, Errors> {
        log::trace!("In apply");

        if self.graph_roots.is_empty() {
            let normal_meta_context = NormalMetaContext::new(
                HashMap::new(),
                Arc::clone(&parent),
                HashMap::new(),
                Vec::new(),
            );

            return Ok(normal_meta_context);
        }

        let result = self
            .graph_roots
            .iter()
            .try_fold(
                None,
                |acc: Option<NormalMetaContext>,
                 graph_root|
                 -> Result<Option<NormalMetaContext>, Errors> {
                    let temp_parent = Arc::new(RwLock::new(GraphNode::detached()));
                    let basis_network = &read_lock!(graph_root).basis_network;
                    let mut next_content_types = Vec::new();



                    if let Some(translation_context) = translation_context.as_ref() {
                        let lock = read_lock!(translation_context);

                        if let Some(translation_network) = lock.translation_networks
                            .as_ref()
                            .ok_or_else(|| Errors::DeficientTranslationContextError(
                                "Could not find translation networks".to_string()
                            ))?
                            .values()
                            .find(|tn| tn.right_lineage == basis_network.lineage)
                        {
                            let (source_normalization_context, source_basis_network): (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>) = {
                                lock.source
                                    .iter()
                                    .find_map(|nc| {
                                        let inner = read_lock!(nc);

                                        inner
                                            .basis_networks
                                            .as_ref()?
                                            .values()
                                            .find(|bn| bn.lineage == translation_network.left_lineage)
                                            .map(|network| (Arc::clone(nc), Arc::clone(network)))
                                    })
                                    .ok_or_else(|| Errors::DeficientNormalizationContextError(
                                        "Could not find a basis network for the translation network's left lineage".to_string()
                                    ))?
                            };
                            next_content_types.extend(source_basis_network.semantic_content_types.clone());

                            let normal_meta_context = source_basis_network
                                .apply(
                                    Arc::clone(&source_normalization_context),
                                    Arc::clone(&temp_parent),
                                    Some(Arc::clone(&translation_context))
                                )?;





                            let source_basis_graph: Arc<BasisGraph> = {
                                let lock = read_lock!(source_normalization_context);
                                lock.basis_graph
                                    .as_ref()
                                    .ok_or_else(|| Errors::DeficientNormalizationContextError(
                                        "Could not find basis graph in source normalization context".to_string()
                                    ))?
                                    .clone()
                            };


                            let source_graph = source_basis_graph
                                .graph_roots
                                .iter()
                                .find(|source_graph_root| {
                                    read_lock!(source_graph_root).basis_network.id == source_basis_network.id
                                });



                            let children = read_lock!(graph_root).children.clone();




                            if children.is_empty() {
                                Self::augment(&normal_meta_context, Arc::clone(&parent))?;
                            } else {

                                if let Some(source_graph) = source_graph {
                                    let source_children = read_lock!(source_graph).children.clone();

                                    for child in source_children {
                                        Self::hierarchize(
                                            Arc::clone(&source_normalization_context),
                                            &normal_meta_context,
                                            Arc::clone(&child),
                                            Arc::clone(&parent),
                                        )?;
                                    }
                                }
                            }


                            if let Some(acc) = acc {
                                let next_contexts = acc
                                    .contexts
                                    .into_iter()
                                    .chain(normal_meta_context.contexts.clone())
                                    .collect();
                                let next_graph_root = Arc::clone(&parent);
                                let next_contexts_lookup = acc
                                    .contexts_lookup
                                    .into_iter()
                                    .chain(normal_meta_context.contexts_lookup)
                                    .collect();

                                next_content_types.extend(acc.semantic_content_types.clone());

                                let next_normal_meta_context = NormalMetaContext::new(
                                    next_contexts,
                                    next_graph_root,
                                    next_contexts_lookup,
                                    next_content_types,
                                );

                                Ok(Some(next_normal_meta_context))
                            } else {
                                let next_normal_meta_context = NormalMetaContext {
                                    contexts: normal_meta_context.contexts.clone(),
                                    graph_root: Arc::clone(&parent),
                                    contexts_lookup: normal_meta_context.contexts_lookup.clone(),
                                    semantic_content_types: normal_meta_context
                                        .semantic_content_types
                                        .clone(),
                                };

                                Ok(Some(next_normal_meta_context))
                            }







                        } else {
                            unimplemented!();
                        }
                    } else {
                        next_content_types.extend(basis_network.semantic_content_types.clone());

                        let normal_meta_context = basis_network
                            .apply(Arc::clone(&normalization_context), Arc::clone(&temp_parent), None)?;

                        let children = read_lock!(graph_root).children.clone();

                        if children.is_empty() {
                            Self::augment(&normal_meta_context, Arc::clone(&parent))?;
                        } else {
                            for child in children {
                                Self::hierarchize(
                                    Arc::clone(&normalization_context),
                                    &normal_meta_context,
                                    Arc::clone(&child),
                                    Arc::clone(&parent),
                                )?;
                            }
                        }

                        if let Some(acc) = acc {
                            let next_contexts = acc
                                .contexts
                                .into_iter()
                                .chain(normal_meta_context.contexts.clone())
                                .collect();
                            let next_graph_root = Arc::clone(&parent);
                            let next_contexts_lookup = acc
                                .contexts_lookup
                                .into_iter()
                                .chain(normal_meta_context.contexts_lookup)
                                .collect();

                            next_content_types.extend(acc.semantic_content_types.clone());

                            let next_normal_meta_context = NormalMetaContext::new(
                                next_contexts,
                                next_graph_root,
                                next_contexts_lookup,
                                next_content_types,
                            );

                            Ok(Some(next_normal_meta_context))
                        } else {
                            let next_normal_meta_context = NormalMetaContext {
                                contexts: normal_meta_context.contexts.clone(),
                                graph_root: Arc::clone(&parent),
                                contexts_lookup: normal_meta_context.contexts_lookup.clone(),
                                semantic_content_types: normal_meta_context
                                    .semantic_content_types
                                    .clone(),
                            };

                            Ok(Some(next_normal_meta_context))
                        }
                    }







                },
            )?
            .unwrap();

        Ok(result)
    }

    fn augment(normal_meta_context: &NormalMetaContext, parent: Graph) -> Result<(), Errors> {
        log::trace!("In augment");

        let instances: Vec<Graph> = read_lock!(normal_meta_context.graph_root).children.clone();

        for instance in &instances {
            write_lock!(instance).parents = vec![Arc::clone(&parent)];
            write_lock!(parent).children.push(Arc::clone(instance));
        }

        Ok(())
    }

    fn hierarchize(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        normal_meta_context: &NormalMetaContext,
        child: Arc<RwLock<BasisGraphNode>>,
        parent: Graph,
    ) -> Result<(), Errors> {
        log::trace!("In hierarchize");

        let Some(traversal) = &read_lock!(child).traversal else {
            return Err(Errors::UnexpectedError(
                "Attempting to hierarchize a network without a Traversal".to_string(),
            ));
        };

        let instances: Vec<Graph> = read_lock!(normal_meta_context.graph_root).children.clone();

        for instance in &instances {
            write_lock!(instance).parents.clear();
        }

        let parent_results: Vec<_> = instances
            .par_iter()
            .map(|instance| {
                let normal_context = normal_meta_context
                    .contexts_lookup
                    .get(&read_lock!(instance).id)
                    .unwrap()
                    .clone();

                Self::get_parent(
                    Arc::clone(&normalization_context),
                    traversal,
                    normal_context,
                    normal_meta_context,
                )
            })
            .collect();

        for (instance, parent_result) in instances.iter().zip(parent_results) {
            if let Some(parent_instance) = parent_result? {
                log::info!("Instance has a parent");

                write_lock!(parent_instance.graph_node)
                    .children
                    .push(Arc::clone(instance));
                write_lock!(instance).parents = vec![Arc::clone(&parent_instance.graph_node)];
            } else {
                log::info!("Instance has no parent");

                write_lock!(instance).parents = vec![Arc::clone(&parent)];
                write_lock!(parent).children.push(Arc::clone(instance));
            }
        }

        Ok(())
    }

    fn get_parent(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        traversal: &Traversal,
        normal_context: Arc<NormalContext>,
        normal_meta_context: &NormalMetaContext,
    ) -> Result<Option<Arc<NormalContext>>, Errors> {
        log::trace!("In get_parent");

        let meta_context = {
            let lock = read_lock!(normalization_context);
            lock.meta_context
                .clone()
                .ok_or(Errors::DeficientNormalizationContextError(
                    "Meta context not provided in normalization context".to_string(),
                ))?
        };

        // We only need to find the parent instance to completely resolve instance hierarchy
        let (anchor_xpath, xslt): (XPath, Xslt) = {
            match &traversal.kind {
                TraversalKind::XPath { .. } => unimplemented!(),
                TraversalKind::Xslt { anchor_xpath, xslt_ctp, .. } => {
                    (anchor_xpath.parse()?, Xslt::new(&xslt_ctp)?)
                }
            }
        };

        for context in &normal_context.contexts {
            let anchor_values = anchor_xpath.traverse(
                Arc::clone(&normalization_context),
                Arc::clone(&context.graph_node),
                &Variables::new(),
                None,
            )?;

            // TODO: what if anchor expression matches multiple values?
            let Some(anchor_graph) = anchor_values.into_iter().next().map(|v| v.graph) else {
                continue;
            };

            let target_values = xslt.traverse(
                Arc::clone(&normalization_context),
                Arc::clone(&anchor_graph),
            )?;

            let Some(parent_graph_node) = target_values.into_iter().next().map(|v| v.graph) else {
                continue;
            };

            let target_context = meta_context
                .contexts_lookup
                .get(&read_lock!(parent_graph_node).id)
                .unwrap()
                .clone();

            if let Some(normal_context) =
                normal_meta_context.contexts_lookup.get(&target_context.id)
            {
                return Ok(Some(normal_context.clone()));
            }
        }

        Ok(None)
    }
}
