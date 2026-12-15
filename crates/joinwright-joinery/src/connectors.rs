//! Joints where a guest's edge meets a host's face: cam and dowel, confirmat, and the
//! screws that hold an applied back.

use crate::frame::JointFrame;
use crate::stations::dowels;
use crate::{Bore, Placed, blind, drill, through};
use joinwright_core::catalog::Rules;
use joinwright_core::connection::ConnectionId;
use joinwright_core::feature::HoleKind;
use joinwright_core::geometry::{Direction, Vec3};
use joinwright_core::hardware::{CamLockSpec, ConfirmatSpec, DowelSpec, ScrewSpec};
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// Everything a joint needs to place its features.
#[derive(Debug, Clone, Copy)]
pub struct JointContext<'a> {
    pub connection: ConnectionId,
    pub host: &'a Part,
    pub guest: &'a Part,
    pub frame: JointFrame,
    pub rules: &'a Rules,
    /// The middle of the structural group that holds the host, as
    /// [`crate::group_centers`] gives it. Cam housings go on the guest face that looks
    /// toward it.
    pub group_center: Vec3,
}

impl JointContext<'_> {
    /// The point on the joint at `along` on the line axis: on the host face, at the
    /// middle of the guest's thickness.
    pub fn on_joint(&self, along: Length) -> Vec3 {
        let f = &self.frame;
        Vec3::ZERO
            .with(f.face_axis, f.face)
            .with(f.guest_axis, f.guest_center)
            .with(f.line_axis, along)
    }

    /// The host face on the far side from the joint.
    pub fn outer_face(&self) -> Length {
        let (bounds, axis) = (&self.host.bounds, self.frame.face_axis);
        if self.frame.into_host.is_positive() {
            bounds.max.get(axis)
        } else {
            bounds.min.get(axis)
        }
    }

    /// The guest face that looks toward the middle of its group, and the direction that
    /// drills into the guest from it. A guest exactly at the middle uses its high face.
    pub fn inside_face(&self) -> (Length, Direction) {
        let axis = self.frame.guest_axis;
        let bounds = &self.guest.bounds;
        if self.frame.guest_center > self.group_center.get(axis) {
            (bounds.min.get(axis), Direction::along(axis, true))
        } else {
            (bounds.max.get(axis), Direction::along(axis, false))
        }
    }

    fn hole(&self, part: &Part, entry: Vec3, direction: Direction, bore: Bore) -> Placed {
        drill(self.connection, part.id, entry, direction, bore)
    }
}

/// A cam and dowel joint. At each station a bolt screws into the host's face and passes
/// through the guest's edge, where a cam in a housing on the guest's inside face pulls
/// it tight. A dowel sits beside each station where there is room.
pub fn cam_dowel(
    ctx: &JointContext,
    cam: &CamLockSpec,
    dowel: &DowelSpec,
    stations: &[Length],
) -> Vec<Placed> {
    let into_host = ctx.frame.into_host;
    let into_guest = into_host.opposite();
    let (inside, into_inside) = ctx.inside_face();
    let mut placed = Vec::new();
    for &station in stations {
        let at = ctx.on_joint(station);
        placed.push(ctx.hole(
            ctx.host,
            at,
            into_host,
            blind(
                HoleKind::CamBoltFace,
                cam.bolt_face_hole_diameter,
                cam.bolt_face_hole_depth,
            ),
        ));
        placed.push(ctx.hole(
            ctx.guest,
            at,
            into_guest,
            blind(
                HoleKind::CamBoltEdge,
                cam.bolt_edge_hole_diameter,
                cam.housing_setback,
            ),
        ));
        let housing = at
            .moved(into_guest, cam.housing_setback)
            .with(ctx.frame.guest_axis, inside);
        placed.push(ctx.hole(
            ctx.guest,
            housing,
            into_inside,
            blind(
                HoleKind::CamHousing,
                cam.housing_diameter,
                cam.housing_depth,
            ),
        ));
    }
    for position in dowels(stations, ctx.rules.system32_pitch) {
        let at = ctx.on_joint(position);
        placed.push(ctx.hole(
            ctx.host,
            at,
            into_host,
            blind(HoleKind::DowelFace, dowel.diameter, dowel.face_hole_depth),
        ));
        placed.push(ctx.hole(
            ctx.guest,
            at,
            into_guest,
            blind(HoleKind::DowelEdge, dowel.diameter, dowel.edge_hole_depth),
        ));
    }
    placed
}

/// Confirmat screws: right through the host from its outer face, into a pilot hole in
/// the guest's edge. The caller checks that the screw is longer than the host is thick.
pub fn confirmat(ctx: &JointContext, screw: &ConfirmatSpec, stations: &[Length]) -> Vec<Placed> {
    let thickness = ctx.host.thickness();
    let pilot = screw.screw_length - thickness + screw.edge_hole_extra;
    screw_joint(
        ctx,
        stations,
        through(
            HoleKind::ConfirmatClearance,
            screw.face_hole_diameter,
            thickness,
        ),
        blind(HoleKind::ConfirmatPilot, screw.edge_hole_diameter, pilot),
    )
}

/// Screws through an applied back into the edges of the frame behind it. The caller
/// checks that the screw is longer than the back is thick.
pub fn back_screws(ctx: &JointContext, screw: &ScrewSpec, stations: &[Length]) -> Vec<Placed> {
    let thickness = ctx.host.thickness();
    screw_joint(
        ctx,
        stations,
        through(HoleKind::ScrewClearance, screw.diameter, thickness),
        blind(
            HoleKind::ScrewPilot,
            screw.pilot_diameter,
            screw.length - thickness,
        ),
    )
}

/// A screw at each station: a clearance hole right through the host from its outer
/// face, and a pilot hole into the guest's edge, both drilled toward the guest.
fn screw_joint(
    ctx: &JointContext,
    stations: &[Length],
    clearance: Bore,
    pilot: Bore,
) -> Vec<Placed> {
    let toward_guest = ctx.frame.into_host.opposite();
    let mut placed = Vec::new();
    for &station in stations {
        let at = ctx.on_joint(station);
        let outside = at.with(ctx.frame.face_axis, ctx.outer_face());
        placed.push(ctx.hole(ctx.host, outside, toward_guest, clearance));
        placed.push(ctx.hole(ctx.guest, at, toward_guest, pilot));
    }
    placed
}
