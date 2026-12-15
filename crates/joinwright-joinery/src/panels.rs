//! Joints where a panel sits in or rests on the host: back grooves and shelf pins.

use crate::connectors::JointContext;
use crate::stations::TooShort;
use crate::{Placed, blind, drill};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::{Feature, Groove, HoleKind};
use joinwright_core::geometry::{Aabb, Axis, Vec3};
use joinwright_core::hardware::ShelfPinSpec;
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// The groove a back panel sits in: the part of the host the back reaches into,
/// widened by the panel clearance around the back's edges and by the extra groove
/// width on the side that faces into the parts that hold the back, the middle of their
/// group. `None` when the back doesn't reach the host.
pub fn back_groove(
    connection: ConnectionId,
    host: &Part,
    back: &Part,
    rules: &Rules,
    group_center: Vec3,
) -> Option<Placed> {
    let bounds = &back.bounds;
    let across = back.thickness_axis;
    let middle = bounds.min.get(across) + bounds.extent(across) / 2;
    let widen_low = middle > group_center.get(across);
    let (mut low, mut high) = (bounds.min, bounds.max);
    for axis in Axis::ALL {
        let (down, up) = if axis != across {
            (rules.back_panel_clearance, rules.back_panel_clearance)
        } else if widen_low {
            (rules.back_groove_extra_width, Length::ZERO)
        } else {
            (Length::ZERO, rules.back_groove_extra_width)
        };
        low = low.with(axis, low.get(axis) - down);
        high = high.with(axis, high.get(axis) + up);
    }
    let region = host.bounds.intersection(&Aabb::from_corners(low, high))?;
    Some(Placed {
        part: host.id,
        feature: Feature::Groove(Groove { connection, region }),
    })
}

/// The pin holes on one side of a shelf: front and back columns on the 32 mm grid, at
/// the row the shelf rests on. A shelf too shallow for two columns gets one.
pub fn shelf_pins(ctx: &JointContext, pin: &ShelfPinSpec) -> Result<Vec<Placed>, TooShort> {
    let frame = &ctx.frame;
    let rules = ctx.rules;
    let (start, end) = frame.span;
    let setback = rules.system32_front_setback;
    let front = start + setback;
    let limit = end - setback;
    if limit < front {
        return Err(TooShort {
            length: end - start,
            min: setback * 2,
        });
    }
    let pitch = rules.system32_pitch.um();
    let back = front + Length::from_um(pitch * ((limit - front).um() / pitch));
    let mut columns = vec![front];
    if back != front {
        columns.push(back);
    }
    let height = ctx.guest.bounds.min.get(frame.guest_axis) - pin.hole_diameter / 2;
    Ok(columns
        .into_iter()
        .map(|column| {
            let entry = Vec3::ZERO
                .with(frame.face_axis, frame.face)
                .with(frame.guest_axis, height)
                .with(frame.line_axis, column);
            drill(
                ctx.connection,
                ctx.host.id,
                entry,
                frame.into_host,
                blind(HoleKind::ShelfPin, pin.hole_diameter, pin.hole_depth),
            )
        })
        .collect())
}
