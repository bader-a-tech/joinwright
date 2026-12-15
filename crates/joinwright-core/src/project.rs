//! The project file: decisions only. Parts are regenerated from templates on load.

use crate::catalog::Catalog;
use crate::piece::{Piece, PieceId, Placement};
use crate::template::{Template, TemplateError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The newest project file schema this build understands.
pub const SCHEMA_VERSION: u32 = 1;

/// One piece in the project file. Serde can't deny unknown keys next to a flattened
/// field, so stray keys are caught by the template's own parameter struct. Every
/// `Template` variant's parameter struct must therefore use `deny_unknown_fields`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceSpec {
    pub id: PieceId,
    pub name: String,
    /// Where the piece stands in the room, if the design says. Left out of the file when
    /// it has none, so files without placements read and write as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
    #[serde(flatten)]
    pub template: Template,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
    #[error("project schema {found} is not a valid version")]
    InvalidSchema { found: u32 },
    #[error("project was designed with catalog {project}, but catalog {loaded} is loaded")]
    CatalogMismatch { project: String, loaded: String },
    #[error("piece {} {piece:?}: {source}", .id.0)]
    Template {
        id: PieceId,
        piece: String,
        #[source]
        source: TemplateError,
    },
    #[error("two pieces share id {}", .0 .0)]
    DuplicatePieceId(PieceId),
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
        /// Just enough of the file to check its version, whatever else it contains.
        #[derive(Deserialize)]
        struct Header {
            schema_version: u32,
        }
        let header: Header = serde_json::from_str(text)?;
        if header.schema_version == 0 {
            return Err(ProjectError::InvalidSchema { found: 0 });
        }
        if header.schema_version > SCHEMA_VERSION {
            return Err(ProjectError::SchemaTooNew {
                found: header.schema_version,
                supported: SCHEMA_VERSION,
            });
        }
        let project: Project = serde_json::from_str(text)?;
        project.check_unique_ids()?;
        Ok(project)
    }

    fn check_unique_ids(&self) -> Result<(), ProjectError> {
        let mut seen = std::collections::BTreeSet::new();
        for spec in &self.pieces {
            if !seen.insert(spec.id) {
                return Err(ProjectError::DuplicatePieceId(spec.id));
            }
        }
        Ok(())
    }

    /// Regenerates every piece from its template.
    pub fn resolve(&self, catalog: &Catalog) -> Result<Vec<Piece>, ProjectError> {
        if !catalog.accepts_version(&self.catalog_version) {
            return Err(ProjectError::CatalogMismatch {
                project: self.catalog_version.clone(),
                loaded: catalog.version.clone(),
            });
        }
        self.check_unique_ids()?;
        self.pieces
            .iter()
            .map(|spec| {
                spec.template
                    .build(spec.id, &spec.name, catalog)
                    .map(|piece| Piece {
                        placement: spec.placement,
                        ..piece
                    })
                    .map_err(|source| ProjectError::Template {
                        id: spec.id,
                        piece: spec.name.clone(),
                        source,
                    })
            })
            .collect()
    }
}
