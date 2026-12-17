use async_trait::async_trait;
use std::sync::Arc;

use crate::basis_field::BasisField;
use crate::basis_group::BasisGroup;
use crate::basis_network::BasisNetwork;
use crate::basis_node::BasisNode;
use crate::classification::Classification;
use crate::document::Document;
use crate::network_relationship::NetworkRelationship;
use crate::node_relationship::NodeRelationship;
use crate::prelude::*;
use crate::translation_node::TranslationNode;
use crate::translation_network::TranslationNetwork;

#[cfg(feature = "yaml-provider")]
pub mod yaml;

#[cfg(feature = "sqlite-provider")]
pub mod sqlite;

#[async_trait]
pub trait Provider: Send + Sync + Sized + 'static {
    async fn get_basis_fields_by_acyclic_subgraph_hash(
        &self,
        acyclic_subgraph_hash: &Hash,
    ) -> Result<Vec<BasisField>, Errors>;
    async fn save_basis_fields(
        &self,
        acyclic_subgraph_hash: &Hash,
        basis_fields: Vec<BasisField>,
    ) -> Result<(), Errors>;
    async fn get_basis_groups_by_acyclic_lineage(
        &self,
        acyclic_lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors>;
    async fn get_basis_groups_by_lineage(
        &self,
        acyclic_lineage: &Lineage,
        lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors>;
    async fn get_basis_groups_by_indexed_lineage(
        &self,
        acyclic_lineage: &Lineage,
        lineage: &Lineage,
        indexed_lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors>;
    async fn save_basis_group(
        &self,
        acyclic_lineage: &Lineage,
        lineage: Option<&Lineage>,
        indexed_lineage: Option<&Lineage>,
        basis_group: Option<BasisGroup>,
    ) -> Result<(), Errors>;
    async fn get_basis_node_by_lineage(
        &self,
        lineage: &Lineage,
    ) -> Result<Option<BasisNode>, Errors>;
    async fn save_basis_node(&self, lineage: &Lineage, basis_node: BasisNode)
        -> Result<(), Errors>;
    async fn get_classification_by_lineage(
        &self,
        lineage: &Lineage,
    ) -> Result<Option<Classification>, Errors>;
    async fn save_classification(
        &self,
        lineage: &Lineage,
        classification: Classification,
    ) -> Result<(), Errors>;
    async fn save_schema_instance_document(
        &self,
        hash: &Hash,
        document: Document,
    ) -> Result<(), Errors>;
    async fn get_instance_document_by_schema_hash(
        &self,
        hash: &Hash,
    ) -> Result<Option<Document>, Errors>;
    async fn get_node_relationships(
        &self,
        left_basis_lineage: &Lineage,
        right_basis_lineage: &Lineage,
    ) -> Result<Option<Vec<NodeRelationship>>, Errors>;
    async fn save_node_relationships(
        &self,
        left_basis_lineage: Lineage,
        right_basis_lineage: Lineage,
        node_relationships: Vec<NodeRelationship>,
    ) -> Result<(), Errors>;
    async fn get_basis_network(
        &self,
        basis_nodes: Vec<Arc<BasisNode>>,
    ) -> Result<Option<BasisNetwork>, Errors>;
    async fn save_basis_network(
        &self,
        basis_nodes: Vec<Arc<BasisNode>>,
        basis_network: BasisNetwork,
    ) -> Result<(), Errors>;
    async fn get_network_relationship(
        &self,
        left: Arc<BasisNetwork>,
        right: Arc<BasisNetwork>,
    ) -> Result<Option<NetworkRelationship>, Errors>;
    async fn save_network_relationship(
        &self,
        left: Arc<BasisNetwork>,
        right: Arc<BasisNetwork>,
        network_relationship: NetworkRelationship,
    ) -> Result<(), Errors>;
    async fn get_translation_node(
        &self,
        translation_network: Arc<TranslationNetwork>,
        basis_node: Arc<BasisNode>
    ) -> Result<Option<Option<TranslationNode>>, Errors>;
    async fn save_translation_node(
        &self,
        translation_network: Arc<TranslationNetwork>,
        basis_node: Arc<BasisNode>,
        translation_node: Option<TranslationNode>,
    ) -> Result<(), Errors>;
    async fn get_translation_network(
        &self,
        left: &Lineage,
        right: &Lineage,
    ) -> Result<Option<Option<TranslationNetwork>>, Errors>;
    async fn save_translation_network(
        &self,
        left: &Lineage,
        right: &Lineage,
        translation_network: Option<TranslationNetwork>
    ) -> Result<(), Errors>;
}

pub struct VoidProvider;

#[async_trait]
impl Provider for VoidProvider {
    async fn get_basis_groups_by_acyclic_lineage(
        &self,
        _acyclic_lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors> {
        Ok(None)
    }
    async fn get_basis_groups_by_lineage(
        &self,
        _acyclic_lineage: &Lineage,
        _lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors> {
        Ok(None)
    }
    async fn get_basis_groups_by_indexed_lineage(
        &self,
        _acyclic_lineage: &Lineage,
        _lineage: &Lineage,
        _indexed_lineage: &Lineage,
    ) -> Result<Option<Vec<BasisGroup>>, Errors> {
        Ok(None)
    }
    async fn save_basis_group(
        &self,
        _acyclic_lineage: &Lineage,
        _lineage: Option<&Lineage>,
        _indexed_lineage: Option<&Lineage>,
        _basis_group: Option<BasisGroup>,
    ) -> Result<(), Errors> {
        Ok(())
    }
    async fn get_basis_node_by_lineage(
        &self,
        _lineage: &Lineage,
    ) -> Result<Option<BasisNode>, Errors> {
        Ok(None)
    }

    async fn save_basis_node(
        &self,
        _lineage: &Lineage,
        _basis_node: BasisNode,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_classification_by_lineage(
        &self,
        _lineage: &Lineage,
    ) -> Result<Option<Classification>, Errors> {
        Ok(None)
    }

    async fn save_classification(
        &self,
        _lineage: &Lineage,
        _classification: Classification,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_basis_fields_by_acyclic_subgraph_hash(
        &self,
        _acyclic_subgraph_hash: &Hash,
    ) -> Result<Vec<BasisField>, Errors> {
        Ok(Vec::new())
    }

    async fn save_basis_fields(
        &self,
        _acyclic_subgraph_hash: &Hash,
        _basis_fields: Vec<BasisField>,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn save_schema_instance_document(
        &self,
        _hash: &Hash,
        _document: Document,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_instance_document_by_schema_hash(
        &self,
        _hash: &Hash,
    ) -> Result<Option<Document>, Errors> {
        Ok(None)
    }

    async fn get_node_relationships(
        &self,
        _left_basis_lineage: &Lineage,
        _right_basis_lineage: &Lineage,
    ) -> Result<Option<Vec<NodeRelationship>>, Errors> {
        Ok(None)
    }

    async fn save_node_relationships(
        &self,
        _left_basis_lineage: Lineage,
        _right_basis_lineage: Lineage,
        _node_relationships: Vec<NodeRelationship>,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_basis_network(
        &self,
        _basis_nodes: Vec<Arc<BasisNode>>,
    ) -> Result<Option<BasisNetwork>, Errors> {
        Ok(None)
    }

    async fn save_basis_network(
        &self,
        _basis_nodes: Vec<Arc<BasisNode>>,
        _basis_network: BasisNetwork,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_network_relationship(
        &self,
        _left: Arc<BasisNetwork>,
        _right: Arc<BasisNetwork>,
    ) -> Result<Option<NetworkRelationship>, Errors> {
        Ok(None)
    }

    async fn save_network_relationship(
        &self,
        _left: Arc<BasisNetwork>,
        _right: Arc<BasisNetwork>,
        _network_relationship: NetworkRelationship,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_translation_node(
        &self,
        _translation_network: Arc<TranslationNetwork>,
        _basis_node: Arc<BasisNode>
    ) -> Result<Option<Option<TranslationNode>>, Errors> {
        Ok(None)
    }

    async fn save_translation_node(
        &self,
        translation_network: Arc<TranslationNetwork>,
        basis_node: Arc<BasisNode>,
        translation_node: Option<TranslationNode>,
    ) -> Result<(), Errors> {
        Ok(())
    }

    async fn get_translation_network(
        &self,
        _left: &Lineage,
        _right: &Lineage,
    ) -> Result<Option<Option<TranslationNetwork>>, Errors> {
        Ok(None)
    }

    async fn save_translation_network(
        &self,
        _left: &Lineage,
        _right: &Lineage,
        _translation_network: Option<TranslationNetwork>
    ) -> Result<(), Errors> {
        Ok(())
    }
}
