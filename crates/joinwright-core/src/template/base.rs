//! What a carcass stands on: the floor, a plinth or legs.

use super::carcass::{CarcassParams, MIN_OPENING, TopBottomStyle, hardware_kind};
use super::{BackStyle, TemplateError};
use crate::catalog::Catalog;
use crate::hardware::{HardwareId, HardwareKind};
use crate::units::Length;
use serde::{Deserialize, Serialize};

/// What a carcass stands on, chosen by `type`. Leave `base` out to stand the carcass
/// on the floor. Either way `height` stays the overall height from the floor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Base {
    /// A board under the front of the carcass, between the sides and joined to them
    /// with the connector. The sides run down to the floor and the bottom sits on top
    /// of the plinth's height, so the carcass needs `top_bottom: "between_sides"`.
    Plinth {
        /// Height of the plinth in millimeters, floor to the underside of the bottom.
        /// At least the catalog's minimum plinth height and room for two connectors
        /// (74 mm in the built-in catalog), and low enough to leave 100 mm inside the
        /// carcass.
        height: Length,
        /// Distance in millimeters from the front of the carcass to the front of the
        /// plinth. Leave it out for the catalog's plinth setback (50 mm in the built-in
        /// catalog).
        #[serde(default)]
        setback: Option<Length>,
    },
    /// Adjustable legs screwed up into the underside of the bottom, four of them, or six
    /// on a carcass wider than the catalog's `leg_middle_from` (1000 mm in the built-in
    /// catalog). The whole carcass stands on the legs, so it is the leg height shorter.
    Legs {
        /// Catalog leg, such as "leg-adjustable-100".
        leg: HardwareId,
    },
}

/// A checked base, with the heights the carcass is built from.
pub(super) enum BaseLayout {
    None,
    Plinth { height: Length, setback: Length },
    Legs { leg: HardwareId, height: Length },
}

impl BaseLayout {
    /// Where the carcass box starts: the floor, or the top of the legs.
    pub(super) fn floor(&self) -> Length {
        match self {
            BaseLayout::Legs { height, .. } => *height,
            BaseLayout::None | BaseLayout::Plinth { .. } => Length::ZERO,
        }
    }

    /// Where the underside of the bottom panel sits.
    pub(super) fn bottom(&self) -> Length {
        match self {
            BaseLayout::None => Length::ZERO,
            BaseLayout::Plinth { height, .. } | BaseLayout::Legs { height, .. } => *height,
        }
    }
}

/// Checks the base of `p`, whose boards are `t` thick, and lays it out.
pub(super) fn layout(
    p: &CarcassParams,
    t: Length,
    catalog: &Catalog,
) -> Result<BaseLayout, TemplateError> {
    let rules = &catalog.rules;
    match &p.base {
        None => Ok(BaseLayout::None),
        Some(Base::Plinth { height, setback }) => {
            if p.top_bottom != TopBottomStyle::BetweenSides {
                return Err(TemplateError::PlinthNeedsSidesToFloor);
            }
            let min = rules
                .min_plinth_height
                .max(rules.system32_front_setback * 2);
            if *height < min {
                return Err(TemplateError::PlinthTooLow {
                    height: *height,
                    min,
                });
            }
            let max = p.height - t * 2 - MIN_OPENING;
            if *height > max {
                return Err(TemplateError::PlinthTooTall {
                    height: *height,
                    max,
                    inside: p.height - t * 2 - *height,
                });
            }
            let setback = setback.unwrap_or(rules.plinth_setback);
            if setback < Length::ZERO {
                return Err(TemplateError::TooSmall {
                    dimension: "plinth setback",
                    min: Length::ZERO,
                    actual: setback,
                });
            }
            let max = box_depth(p, catalog) - t;
            if setback > max {
                return Err(TemplateError::TooLarge {
                    dimension: "plinth setback",
                    max,
                    actual: setback,
                });
            }
            Ok(BaseLayout::Plinth {
                height: *height,
                setback,
            })
        }
        Some(Base::Legs { leg }) => {
            let HardwareKind::Leg(spec) = hardware_kind(leg, catalog, "leg")? else {
                unreachable!("hardware_kind already checked the kind");
            };
            let min = spec.height + t * 2 + MIN_OPENING;
            if p.height < min {
                return Err(TemplateError::TooSmall {
                    dimension: "height",
                    min,
                    actual: p.height,
                });
            }
            Ok(BaseLayout::Legs {
                leg: leg.clone(),
                height: spec.height,
            })
        }
    }
}

/// The depth of the sides: the whole depth, less an applied back.
fn box_depth(p: &CarcassParams, catalog: &Catalog) -> Length {
    match &p.back {
        BackStyle::Applied { material, .. } => {
            p.depth
                - catalog
                    .material(material)
                    .map_or(Length::ZERO, |m| m.thickness)
        }
        _ => p.depth,
    }
}
