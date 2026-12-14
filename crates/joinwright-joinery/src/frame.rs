//! Where two parts meet: the geometry every joint is placed in.

use joinwright_core::geometry::{Axis, Direction};
use joinwright_core::part::Part;
use joinwright_core::units::Length;

/// The geometry of a joint between a host's face and a guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointFrame {
    /// The host's thickness axis, across the joint.
    pub face_axis: Axis,
    /// Where the host face that receives the joint lies on `face_axis`.
    pub face: Length,
    /// The direction from that face into the host.
    pub into_host: Direction,
    /// The guest's thickness axis.
    pub guest_axis: Axis,
    /// The axis the joint runs along: neither `face_axis` nor `guest_axis`.
    pub line_axis: Axis,
    /// The middle of the guest's thickness, on `guest_axis`.
    pub guest_center: Length,
    /// Where the guest starts and ends along `line_axis`.
    pub span: (Length, Length),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Both parts have their thickness along the same axis, so they meet face to face.
    FaceToFace,
    /// The guest's edge doesn't touch the host's face.
    NotTouching,
    /// The guest overlaps the host across the joint.
    Overlapping,
    /// The guest runs past the edges of the host's face.
    EdgeOffFace,
}

/// A guest whose end edge sits flat against the host's face, as in cam, confirmat and
/// back screw joints.
pub fn edge_to_face(host: &Part, guest: &Part) -> Result<JointFrame, FrameError> {
    let frame = facing(host, guest)?;
    let axis = frame.face_axis;
    let touching = if frame.into_host.is_positive() {
        guest.bounds.max.get(axis) == host.bounds.min.get(axis)
    } else {
        guest.bounds.min.get(axis) == host.bounds.max.get(axis)
    };
    if touching {
        Ok(frame)
    } else {
        Err(FrameError::NotTouching)
    }
}

/// A guest beside the host's face, touching it or not, as with a shelf on pins.
pub fn facing(host: &Part, guest: &Part) -> Result<JointFrame, FrameError> {
    let face_axis = host.thickness_axis;
    let guest_axis = guest.thickness_axis;
    if guest_axis == face_axis {
        return Err(FrameError::FaceToFace);
    }
    let (h, g) = (&host.bounds, &guest.bounds);
    let (face, into_host) = if g.min.get(face_axis) >= h.max.get(face_axis) {
        (h.max.get(face_axis), Direction::along(face_axis, false))
    } else if g.max.get(face_axis) <= h.min.get(face_axis) {
        (h.min.get(face_axis), Direction::along(face_axis, true))
    } else {
        return Err(FrameError::Overlapping);
    };
    let line_axis = Axis::ALL
        .into_iter()
        .find(|&axis| axis != face_axis && axis != guest_axis)
        .expect("two different axes leave a third");
    for axis in [guest_axis, line_axis] {
        if g.min.get(axis) < h.min.get(axis) || g.max.get(axis) > h.max.get(axis) {
            return Err(FrameError::EdgeOffFace);
        }
    }
    let (low, high) = (g.min.get(guest_axis), g.max.get(guest_axis));
    Ok(JointFrame {
        face_axis,
        face,
        into_host,
        guest_axis,
        line_axis,
        guest_center: low + (high - low) / 2,
        span: (g.min.get(line_axis), g.max.get(line_axis)),
    })
}
