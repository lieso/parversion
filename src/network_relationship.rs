use serde::{Deserialize, Serialize};

use crate::prelude::*;
use crate::traversal::Traversal;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum NetworkRelationshipType {
    ParentChild { traversal: Traversal },
    NoRelationship,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct NetworkRelationship {
    pub id: ID,
    pub left_basis_lineage: Lineage,
    pub right_basis_lineage: Lineage,
    pub relationship_type: NetworkRelationshipType,
}
