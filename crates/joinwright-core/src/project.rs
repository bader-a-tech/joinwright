//! The project file: decisions only. Parts are regenerated from templates on load.

use crate::catalog::Catalog;
use crate::piece::{Piece, PieceId};
use crate::template::{Template, TemplateError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The newest project file schema this build understands.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceSpec {
    pub id: PieceId,
    pub name: String,
    #[serde(flatten)]
    pub template: Template,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub schema_version: u32,
    /// The catalog version the project was designed against.
    pub catalog_version: String,
    pub pieces: Vec<PieceSpec>,
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("project JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("project schema {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("project was designed with catalog {project}, but catalog {loaded} is loaded")]
    CatalogMismatch { project: String, loaded: String },
    #[error("piece {piece:?}: {source}")]
    Template {
        piece: String,
        #[source]
        source: TemplateError,
    },
}

impl Project {
    pub fn new(catalog: &Catalog) -> Self {
        Project {
            schema_version: SCHEMA_VERSION,
            catalog_version: catalog.version.clone(),
            pieces: Vec::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a project always serializes")
    }

    pub fn from_json(text: &str) -> Result<Project, ProjectError> {
        let project: Project = serde_json::from_str(text)?;
        if project.schema_version > SCHEMA_VERSION {
            return Err(ProjectError::SchemaTooNew {
                found: project.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        Ok(project)
    }

    /// Regenerates every piece from its template.
    pub fn resolve(&self, catalog: &Catalog) -> Result<Vec<Piece>, ProjectError> {
        if self.catalog_version != catalog.version {
            return Err(ProjectError::CatalogMismatch {
                project: self.catalog_version.clone(),
                loaded: catalog.version.clone(),
            });
        }
        self.pieces
            .iter()
            .map(|spec| {
                spec.template
                    .build(spec.id, &spec.name, catalog)
                    .map_err(|source| ProjectError::Template {
                        piece: spec.name.clone(),
                        source,
                    })
            })
            .collect()
    }
}
