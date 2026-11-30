wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::num::NonZeroU32;

use craft::plugin::commands;
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::dialog_provider;
use exports::craft::plugin::entry::Guest;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

const HEAD_DIAMETER_ALLOWANCE: f64 = 0.4;
const HEAD_DEPTH_ALLOWANCE: f64 = 0.1;
const HEAD_BACKING: f64 = 0.5;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    face: Vec<FacePick>,
    center: Vec<PointPick>,
    system: ThreadSystem,
    size: Option<String>,
    fit: f64,
    relief_diameter: f64,
    tip_diameter: f64,
    through: bool,
    depth: f64,
    clearance_depth: f64,
    clearance_bodies: Vec<BodyPick>,
    clearance_diameter: f64,
    head_style: HeadStyle,
    head_angle: f64,
    head_depth: f64,
    head_diameter: f64,
    head_face: Vec<FacePick>,
    lead: f64,
    rotation: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            face: Vec::new(),
            center: Vec::new(),
            system: ThreadSystem::Metric,
            size: None,
            fit: 0.0,
            relief_diameter: 3.2,
            tip_diameter: 2.4,
            through: false,
            depth: 8.0,
            clearance_depth: 0.0,
            clearance_bodies: Vec::new(),
            clearance_diameter: 0.0,
            head_style: HeadStyle::SocketHead,
            head_angle: 0.0,
            head_depth: 0.0,
            head_diameter: 0.0,
            head_face: Vec::new(),
            lead: 0.6,
            rotation: 0.0,
        }
    }
}

impl Settings {
    fn screw_size(&self) -> &str {
        self.size.as_deref().unwrap_or(self.system.default_size())
    }

    fn pilot_diameters(&self) -> Result<(f64, f64), PluginError> {
        let size = self.screw_size();
        if size == "Custom" {
            return Ok((self.relief_diameter, self.tip_diameter));
        }
        let (diameter, pitch) = self.system.dimensions_mm(size).ok_or_else(|| {
            invalid(
                "size",
                "Choose a screw size from the selected thread system.",
            )
        })?;
        let tip = match size {
            "M3" => 2.4,
            "M4" => 3.2,
            "M5" => 4.0,
            _ => diameter - 1.1 * pitch,
        };
        Ok((diameter + 0.2 + self.fit, tip + self.fit))
    }

    fn clearance_targets(&self, pilot_body: &str) -> Vec<&str> {
        self.clearance_bodies
            .iter()
            .map(|body| body.name.as_str())
            .filter(|body| *body != pilot_body)
            .collect()
    }

    fn shank_diameter(&self, relief: f64, has_upper_bodies: bool) -> Result<f64, PluginError> {
        if self.clearance_depth == 0.0 && !has_upper_bodies {
            return Ok(0.0);
        }
        if self.clearance_diameter == 0.0 {
            return Ok(relief + 0.3);
        }
        if self.clearance_diameter < relief - 1e-9 {
            return Err(invalid(
                "clearance_diameter",
                format!(
                    "Use a clearance diameter of at least {relief:.3} mm to cover the pilot hole."
                ),
            ));
        }
        Ok(self.clearance_diameter)
    }

    fn opening_diameter(&self, has_upper_bodies: bool) -> Result<f64, PluginError> {
        let (relief, _) = self.pilot_diameters()?;
        Ok(self.shank_diameter(relief, has_upper_bodies)?.max(relief))
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
enum HeadStyle {
    #[serde(rename = "Socket head")]
    SocketHead,
    Countersunk,
}

#[derive(Deserialize)]
enum ThreadSystem {
    Metric,
    Imperial,
}

impl ThreadSystem {
    fn default_size(&self) -> &'static str {
        match self {
            Self::Metric => "M3",
            Self::Imperial => "1/4-20 UNC",
        }
    }

    fn dimensions_mm(&self, size: &str) -> Option<(f64, f64)> {
        match self {
            Self::Metric => {
                let pitch = match size {
                    "M1.5" | "M1.6" | "M1.7" | "M1.8" => 0.35,
                    "M2" => 0.40,
                    "M2.2" | "M2.5" => 0.45,
                    "M3" => 0.50,
                    "M3.5" => 0.60,
                    "M4" => 0.70,
                    "M4.5" => 0.75,
                    "M5" => 0.80,
                    "M5.5" => 0.90,
                    "M6" | "M7" => 1.00,
                    "M8" | "M9" => 1.25,
                    "M10" | "M11" => 1.50,
                    "M12" => 1.75,
                    _ => return None,
                };
                Some((size.strip_prefix('M')?.parse().ok()?, pitch))
            }
            Self::Imperial => {
                // The manifest filters the valid Unified size, pitch, and series combinations.
                let (designation, series) = size.split_once(' ')?;
                if !matches!(series, "UNC" | "UNF") {
                    return None;
                }
                let (diameter, pitch) = designation.split_once('-')?;
                let tpi = pitch.parse::<NonZeroU32>().ok()?;
                let diameter_inches = if let Some(gauge) = diameter.strip_prefix('#') {
                    0.060 + 0.013 * f64::from(gauge.parse::<u32>().ok()?)
                } else {
                    let (numerator, denominator) = diameter.split_once('/')?;
                    let denominator = denominator.parse::<NonZeroU32>().ok()?;
                    f64::from(numerator.parse::<u32>().ok()?) / f64::from(denominator.get())
                };
                Some((diameter_inches * 25.4, 25.4 / f64::from(tpi.get())))
            }
        }
    }

    fn socket_head_mm(&self, size: &str) -> Option<(f64, f64)> {
        let (diameter, _) = self.dimensions_mm(size)?;
        let head = match self {
            Self::Metric => {
                // ISO 4762 plain-head diameters, with estimates between listed sizes.
                const TABLE: [(f64, f64); 11] = [
                    (0.0, 0.0),
                    (1.6, 3.0),
                    (2.0, 3.8),
                    (2.5, 4.5),
                    (3.0, 5.5),
                    (4.0, 7.0),
                    (5.0, 8.5),
                    (6.0, 10.0),
                    (8.0, 13.0),
                    (10.0, 16.0),
                    (12.0, 18.0),
                ];
                let pair = TABLE.windows(2).find(|pair| diameter <= pair[1].0)?;
                let (small, small_head) = pair[0];
                let (large, large_head) = pair[1];
                small_head + (diameter - small) / (large - small) * (large_head - small_head)
            }
            Self::Imperial => {
                // ASME B18.3 socket head diameters in inches.
                let (major, _) = size.split_once('-')?;
                let inches = match major {
                    "#0" => 0.096,
                    "#1" => 0.118,
                    "#2" => 0.140,
                    "#3" => 0.161,
                    "#4" => 0.183,
                    "#5" => 0.205,
                    "#6" => 0.226,
                    "#8" => 0.270,
                    "#10" => 0.312,
                    "#12" => 0.324,
                    "1/4" => 0.375,
                    "5/16" => 0.469,
                    "3/8" => 0.562,
                    "7/16" => 0.656,
                    "1/2" => 0.750,
                    "5/8" => 0.938,
                    "3/4" => 1.125,
                    _ => return None,
                };
                inches * 25.4
            }
        };
        Some((head, diameter))
    }

    fn countersunk_head_mm(&self, size: &str) -> Option<f64> {
        let (diameter, _) = self.dimensions_mm(size)?;
        match self {
            // ISO 10642 theoretical sharp-corner diameter. Smaller sizes use the same ratio.
            Self::Metric => Some(2.24 * diameter),
            Self::Imperial => {
                // ASME B18.3 flat socket head diameters, with a #12 supplier dimension.
                let (major, _) = size.split_once('-')?;
                let inches = match major {
                    "#0" => 0.138,
                    "#1" => 0.168,
                    "#2" => 0.197,
                    "#3" => 0.226,
                    "#4" => 0.255,
                    "#5" => 0.281,
                    "#6" => 0.307,
                    "#8" => 0.359,
                    "#10" => 0.411,
                    "#12" => 0.438,
                    "1/4" => 0.531,
                    "5/16" => 0.656,
                    "3/8" => 0.781,
                    "7/16" => 0.844,
                    "1/2" => 0.938,
                    "5/8" => 1.188,
                    "3/4" => 1.438,
                    _ => return None,
                };
                Some(inches * 25.4)
            }
        }
    }

    fn countersink_angle(&self) -> f64 {
        match self {
            Self::Metric => 90.0,
            Self::Imperial => 82.0,
        }
    }
}

#[derive(Deserialize)]
struct FacePick {
    body: String,
    index: u64,
    point: [f64; 3],
}

#[derive(Deserialize)]
struct BodyPick {
    name: String,
}

#[derive(Deserialize)]
struct PointPick {
    sketch: u64,
    id: String,
}

#[derive(Deserialize)]
struct SketchPoint {
    id: String,
    world: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct SketchPoints {
    points: Vec<SketchPoint>,
}

#[derive(Deserialize)]
struct SketchPlane {
    world_plane: Option<Plane>,
}

#[derive(Deserialize)]
struct ModelFace {
    index: u64,
    name: String,
    plane_normal: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct ModelFaces {
    faces: Vec<ModelFace>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum PointClass {
    Inside,
    Outside,
    On,
}

#[derive(Deserialize)]
struct ClassifiedPoint {
    class: PointClass,
    face: Option<String>,
    normal: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct PointClassifications {
    results: Vec<ClassifiedPoint>,
}

struct FeatureNames(BTreeSet<String>);

impl FeatureNames {
    fn read() -> Result<Self, PluginError> {
        #[derive(Deserialize)]
        struct Feature {
            name: String,
        }

        #[derive(Deserialize)]
        struct Document {
            timeline: Vec<Feature>,
        }

        let document: Document = read(
            "document.inspect",
            json!({"timeline": "summary", "bodies": false}),
        )?;
        Ok(Self(
            document
                .timeline
                .into_iter()
                .map(|feature| feature.name.to_ascii_lowercase())
                .collect(),
        ))
    }

    fn reserve(&mut self, name: String) -> String {
        let mut candidate = name.clone();
        let mut suffix = 2;
        while !self.0.insert(candidate.to_ascii_lowercase()) {
            candidate = format!("{name} ({suffix})");
            suffix += 1;
        }
        candidate
    }
}

#[derive(Deserialize)]
struct Plane {
    origin: [f64; 3],
    x_dir: [f64; 3],
    y_dir: [f64; 3],
}

#[derive(Clone, Copy, Default)]
struct HeadRecess {
    depth: f64,
    diameter: f64,
    angle: Option<f64>,
}

impl HeadRecess {
    fn depth_field(self) -> &'static str {
        if self.angle.is_some() {
            "head_diameter"
        } else {
            "head_depth"
        }
    }
}

struct HeadSeat<'a> {
    face: &'a FacePick,
    centers: Vec<[f64; 3]>,
    recess: HeadRecess,
}

struct Plugin;

impl Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        if entry != "pilot-hole" {
            return Err(invalid("entry", "Choose Pilot Hole."));
        }
        let settings: Settings =
            serde_json::from_str(&params).map_err(|error| invalid("params", error.to_string()))?;
        Ok(cut_pilot_holes(&settings)?.to_string())
    }
}

impl dialog_provider::Guest for Plugin {
    fn update_fields(_entry: String, values: String) -> Result<String, PluginError> {
        let settings: Settings =
            serde_json::from_str(&values).map_err(|error| invalid("params", error.to_string()))?;
        let has_clearance_body = !settings.clearance_bodies.is_empty();
        let has_head_face = !settings.head_face.is_empty();
        let countersunk = settings.head_style == HeadStyle::Countersunk;
        let mut fields = json!({
            "clearance_depth": {"visible": has_clearance_body},
            "clearance_diameter": {"visible": has_clearance_body},
            "head_style": {"visible": has_head_face},
            "head_depth": {"visible": has_head_face && !countersunk},
            "head_diameter": {"visible": has_head_face},
            "head_angle": {"visible": has_head_face && countersunk},
        });
        if has_clearance_body
            && settings.clearance_diameter == 0.0
            && let Ok((relief, _)) = settings.pilot_diameters()
        {
            fields["clearance_diameter"]["value"] = json!(relief + 0.3);
        }
        if has_head_face {
            let has_upper_bodies = settings.clearance_bodies.iter().any(|body| {
                settings
                    .face
                    .first()
                    .is_none_or(|entry| entry.body != body.name)
            });
            if settings.head_diameter == 0.0
                && let Some(diameter) = preset_head_diameter(&settings)
                && settings
                    .opening_diameter(has_upper_bodies)
                    .is_ok_and(|opening| diameter > opening + 1e-9)
            {
                fields["head_diameter"]["value"] = json!(diameter + HEAD_DIAMETER_ALLOWANCE);
            }
            if countersunk {
                if settings.head_angle == 0.0 {
                    fields["head_angle"]["value"] = json!(settings.system.countersink_angle());
                }
            } else if settings.head_depth == 0.0
                && let Ok(Some(depth)) = dialog_head_depth(&settings)
            {
                fields["head_depth"]["value"] = json!(depth);
            }
        }
        Ok(fields.to_string())
    }
}

fn cut_pilot_holes(settings: &Settings) -> Result<Value, PluginError> {
    let [pick] = settings.face.as_slice() else {
        return Err(invalid("face", "Pick one flat face on the body to cut."));
    };
    let label = settings.screw_size();
    let (relief_diameter, tip_diameter) = settings.pilot_diameters()?;
    if relief_diameter - tip_diameter < 0.1 - 1e-9 {
        return Err(invalid(
            "tip_diameter",
            "The rib-tip diameter must be at least 0.10 mm smaller than the relief diameter.",
        ));
    }
    let clearance_depth = settings.clearance_depth;
    let clearance_bodies = settings.clearance_targets(&pick.body);
    let inward_clearance = clearance_depth > 0.0;
    let outward_clearance = !clearance_bodies.is_empty();
    let clearance_diameter = settings.shank_diameter(relief_diameter, outward_clearance)?;
    let opening_diameter = clearance_diameter.max(relief_diameter);
    let (face_name, outward) = planar_face(pick, "face")?;
    let centers = resolve_centers(&settings.center, pick.point)?;
    if !points_on_face(&pick.body, &face_name, &centers) {
        return Err(invalid(
            "center",
            "Place every hole center on the selected face, in solid material.",
        ));
    }
    let head_seat = resolve_head_seat(
        settings,
        pick,
        &clearance_bodies,
        outward,
        &centers,
        opening_diameter,
    )?;
    let head = head_seat
        .as_ref()
        .map_or(HeadRecess::default(), |seat| seat.recess);
    let head_sets_lead_start = !outward_clearance && head.depth > clearance_depth;
    let lead_start = if head_sets_lead_start {
        head.depth
    } else {
        clearance_depth
    };
    let rib_start = lead_start + settings.lead;
    if !settings.through && rib_start >= settings.depth {
        return Err(if head_sets_lead_start {
            invalid(
                head.depth_field(),
                "The head recess and lead-in must leave room for ribs within the blind hole depth.",
            )
        } else if inward_clearance {
            invalid(
                "clearance_depth",
                "The clearance and lead-in must leave room for ribs within the blind hole depth.",
            )
        } else {
            invalid(
                "lead",
                "The lead-in must be shorter than the blind hole depth.",
            )
        });
    }
    let before = body_volume(&pick.body)?;
    let mut names = FeatureNames::read()?;
    let (profile, plane) = create_sketch(pick, &names.reserve(format!("{label} pilot profile")))?;

    // Put one rib toward the build plate when the hole axis is horizontal.
    let down = [-plane.x_dir[2], -plane.y_dir[2]];
    let base_angle = if down[0].hypot(down[1]) > 1e-6 {
        down[1].atan2(down[0])
    } else {
        0.0
    };
    let angle = base_angle + settings.rotation.to_radians();
    let relief = relief_diameter / 2.0;
    let tip = tip_diameter / 2.0;
    let count = centers.len();
    let mut profiles = Vec::with_capacity(count);
    for (index, &center) in centers.iter().enumerate() {
        profiles.push(draw_profile(
            plane.project(center),
            relief,
            tip,
            angle,
            index,
        )?);
    }
    let curves: Vec<_> = profiles.iter().flatten().collect();
    finish_sketch(&curves, count)?;

    // Attach the profiles before any cut changes the entry face.
    let lead = if settings.lead > 0.0 {
        Some(circle_sketch(
            pick,
            &names.reserve(format!("{label} lead-in profile")),
            &centers,
            relief,
        )?)
    } else {
        None
    };
    let clearance = if inward_clearance || outward_clearance {
        Some(circle_sketch(
            pick,
            &names.reserve(format!("{label} bolt clearance profile")),
            &centers,
            clearance_diameter / 2.0,
        )?)
    } else {
        None
    };

    let mut feature_ids = vec![profile];
    feature_ids.extend(lead.iter().map(|(sketch, _, _)| *sketch));
    feature_ids.extend(clearance.iter().map(|(sketch, _, _)| *sketch));

    if let Some(seat) = &head_seat {
        let (sketch, points) = create_head_points(
            seat.face,
            &names.reserve(format!("{label} head recess centers")),
            &settings.center,
            seat.centers[0],
        )?;
        // Start the recess on the intact face before the shank and pilot open it.
        let purpose = if head.angle.is_some() {
            "countersink"
        } else {
            "bolt head recess"
        };
        let mut cut = json!({
            "sketch": sketch, "points": points, "type": "simple",
            "name": names.reserve(format!("{label} {purpose}")), "targets": [seat.face.body],
            "diameter": head.diameter, "depth": format!("{} mm", head.depth),
        });
        if let Some(angle) = head.angle {
            cut["type"] = json!("countersink");
            cut["diameter"] = json!(opening_diameter);
            cut["cs_diameter"] = json!(head.diameter);
            cut["cs_angle"] = json!(angle);
        }
        feature_ids.push(sketch);
        feature_ids.push(cut_feature("solid.hole", cut, head.depth_field())?);
    }

    let purpose = if count == 1 {
        "self-forming pilot hole"
    } else {
        "self-forming pilot holes"
    };
    let mut cut = json!({
        "sketch": profile,
        "profiles": profiles.iter().map(|curves| json!({"curves": curves})).collect::<Vec<_>>(),
        "name": names.reserve(format!("{label} {purpose}")),
        "operation": "cut",
        "direction": plane.inward(outward),
        "targets": [pick.body],
    });
    if settings.through {
        cut["through_all"] = json!(true);
    } else {
        cut["distance"] = json!(format!("{} mm", settings.depth));
    }
    let feature = cut_feature("solid.extrude", cut, "face")?;
    feature_ids.push(feature);
    if let Some((sketch, cut_plane, profiles)) = clearance {
        let inward = cut_plane.inward(outward);
        if inward_clearance {
            feature_ids.push(cut_feature(
                "solid.extrude",
                json!({
                    "sketch": sketch, "name": names.reserve(format!("{label} bolt clearance")), "operation": "cut",
                    "profiles": profiles, "direction": inward,
                    "distance": format!("{clearance_depth} mm"), "targets": [pick.body],
                }),
                "face",
            )?);
        }
        if outward_clearance {
            let direction = if inward == "negative" {
                "positive"
            } else {
                "negative"
            };
            feature_ids.push(cut_feature(
                "solid.extrude",
                json!({
                    "sketch": sketch, "name": names.reserve(format!("{label} bolt clearance above")), "operation": "cut",
                    "profiles": profiles, "direction": direction,
                    "through_all": true, "targets": clearance_bodies,
                }),
                "clearance_bodies",
            )?);
        }
    }
    if let Some((sketch, lead_plane, profiles)) = lead {
        // End the cone inside the pilot opening so it blends out before the cone floor.
        let taper = -((relief - tip + 0.05) / settings.lead).atan().to_degrees();
        let direction = lead_plane.inward(outward);
        let offset = if direction == "negative" {
            -lead_start
        } else {
            lead_start
        };
        feature_ids.push(cut_feature(
            "solid.extrude",
            json!({
                "sketch": sketch, "name": names.reserve(format!("{label} screw lead-in")), "operation": "cut",
                "profiles": profiles, "direction": direction, "distance": format!("{} mm", settings.lead),
                "start_offset": format!("{offset} mm"), "taper": taper, "targets": [pick.body],
            }),
            "face",
        )?);
    }
    if lead_start > 0.0 {
        let probe_depth = if settings.through {
            rib_start + 0.01
        } else {
            rib_start + (0.5 * (settings.depth - rib_start)).min(0.01)
        };
        if !ribs_present(
            &pick.body,
            &centers,
            &plane,
            outward,
            angle,
            (relief + tip) / 2.0,
            probe_depth,
        )? {
            return Err(invalid(
                if head_sets_lead_start {
                    head.depth_field()
                } else {
                    "clearance_depth"
                },
                "Each hole needs solid material for all three ribs below the clearance and lead-in.",
            ));
        }
    }
    if let Some(seat) = &head_seat {
        check_head_seat(
            &seat.face.body,
            &seat.centers,
            &plane,
            outward,
            opening_diameter,
            head,
        )?;
    }
    if body_volume(&pick.body)? >= before - 1e-6 {
        return Err(invalid(
            "face",
            "The hole did not remove material from the selected body.",
        ));
    }
    let group = run(
        "timeline.group",
        json!({"name": format!("{label} Self-Forming Threads"), "features": feature_ids}),
    )?;
    let history_group: u64 = decode(
        &group["group"],
        "face",
        "SolidCraft did not return a History group.",
    )?;
    Ok(json!({
        "body": pick.body, "feature": feature, "history_group": history_group, "size": label,
        "relief_diameter_mm": relief_diameter, "rib_tip_diameter_mm": tip_diameter, "through": settings.through,
        "clearance_depth_mm": clearance_depth, "clearance_diameter_mm": clearance_diameter,
        "head_depth_mm": head.depth, "head_diameter_mm": head.diameter, "head_angle_deg": head.angle,
        "hole_count": count,
    }))
}

fn resolve_centers(
    picks: &[PointPick],
    face_point: [f64; 3],
) -> Result<Vec<[f64; 3]>, PluginError> {
    if picks.is_empty() {
        return Ok(vec![face_point]);
    }

    let mut sketches = BTreeMap::new();
    let mut centers: Vec<[f64; 3]> = Vec::with_capacity(picks.len());
    for point in picks {
        let sketch = match sketches.entry(point.sketch) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(read::<SketchPoints>(
                "sketch.inspect",
                json!({"sketch": point.sketch}),
            )?),
        };
        let center = sketch
            .points
            .iter()
            .find(|selected| selected.id == point.id)
            .and_then(|selected| selected.world)
            .ok_or_else(|| {
                invalid(
                    "center",
                    "Pick existing 2D sketch points on the entry face.",
                )
            })?;
        if centers.iter().any(|other| {
            let delta = std::array::from_fn(|axis| center[axis] - other[axis]);
            dot(delta, delta) < 1e-12
        }) {
            return Err(invalid(
                "center",
                "Pick a different location for each hole.",
            ));
        }
        centers.push(center);
    }
    Ok(centers)
}

impl Plane {
    fn project(&self, point: [f64; 3]) -> [f64; 2] {
        let delta = std::array::from_fn(|i| point[i] - self.origin[i]);
        [dot(delta, self.x_dir), dot(delta, self.y_dir)]
    }

    fn inward(&self, outward: [f64; 3]) -> &'static str {
        if dot(cross(self.x_dir, self.y_dir), outward) > 0.0 {
            "negative"
        } else {
            "positive"
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn cross(x: [f64; 3], y: [f64; 3]) -> [f64; 3] {
    [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ]
}

fn planar_face(pick: &FacePick, field: &str) -> Result<(String, [f64; 3]), PluginError> {
    let faces: ModelFaces = read("model.faces", json!({"body": pick.body}))?;
    let face = faces
        .faces
        .into_iter()
        .find(|face| face.index == pick.index)
        .ok_or_else(|| invalid(field, "Pick the face again."))?;
    let normal = face
        .plane_normal
        .ok_or_else(|| invalid(field, "Pick a flat face for the hole."))?;
    Ok((face.name, normal))
}

fn classify_points(
    body: &str,
    face: Option<&str>,
    points: &[[f64; 3]],
) -> Result<Vec<ClassifiedPoint>, PluginError> {
    #[derive(Serialize)]
    struct Query<'a> {
        body: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        face: Option<&'a str>,
        points: &'a [[f64; 3]],
    }
    Ok(
        read::<PointClassifications>("inspect.classify_points", Query { body, face, points })?
            .results,
    )
}

fn points_on_face(body: &str, face: &str, centers: &[[f64; 3]]) -> bool {
    classify_points(body, Some(face), centers).is_ok_and(|results| {
        results.len() == centers.len()
            && results
                .iter()
                .all(|point| point.class == PointClass::On && point.face.as_deref() == Some(face))
    })
}

fn resolve_head_face<'a>(
    entry: &'a FacePick,
    selected: Option<&'a FacePick>,
    clearance_bodies: &[&str],
    outward: [f64; 3],
    centers: &[[f64; 3]],
) -> Result<(&'a FacePick, Vec<[f64; 3]>), PluginError> {
    if clearance_bodies.is_empty() {
        if selected.is_some_and(|face| face.body != entry.body || face.index != entry.index) {
            return Err(invalid(
                "head_face",
                "Use the entry face for a single-part head recess.",
            ));
        }
        return Ok((entry, centers.to_vec()));
    }
    let face = selected
        .filter(|face| clearance_bodies.contains(&face.body.as_str()))
        .ok_or_else(|| {
            invalid(
                "head_face",
                "Pick the exposed head seat face on one of the clearance bodies.",
            )
        })?;
    let (face_name, normal) = planar_face(face, "head_face")?;
    let offset = dot(
        std::array::from_fn(|axis| face.point[axis] - entry.point[axis]),
        outward,
    );
    if dot(normal, outward) < 1.0 - 1e-9 || offset <= 1e-6 {
        return Err(invalid(
            "head_face",
            "Pick an exposed face above and parallel to the pilot entry face.",
        ));
    }
    let projected: Vec<_> = centers
        .iter()
        .map(|center| std::array::from_fn(|axis| center[axis] + offset * outward[axis]))
        .collect();
    if !points_on_face(&face.body, &face_name, &projected) {
        return Err(invalid(
            "head_face",
            "Every hole center must reach the selected head seat face.",
        ));
    }
    Ok((face, projected))
}

fn create_sketch(pick: &FacePick, name: &str) -> Result<(u64, Plane), PluginError> {
    let result = run(
        "sketch.create",
        json!({
            "plane": {"face": pick.point, "body": pick.body, "index": pick.index},
            "project_edges": false, "name": name,
        }),
    )?;
    let id = decode(
        &result["sketch"],
        "face",
        "SolidCraft did not return a sketch ID.",
    )?;
    let sketch: SketchPlane = read("sketch.inspect", json!({"sketch": id}))?;
    let plane = sketch
        .world_plane
        .ok_or_else(|| invalid("face", "SolidCraft did not return the sketch plane."))?;
    Ok((id, plane))
}

fn circle_sketch(
    pick: &FacePick,
    name: &str,
    centers: &[[f64; 3]],
    radius: f64,
) -> Result<(u64, Plane, Vec<Value>), PluginError> {
    #[derive(Serialize)]
    struct Circle<'a> {
        id: &'a str,
        center: [f64; 2],
        radius: f64,
    }
    let (sketch, plane) = create_sketch(pick, name)?;
    let mut circles = Vec::with_capacity(centers.len());
    for (index, &center) in centers.iter().enumerate() {
        let id = format!("mouth{}", hole_suffix(index));
        call(
            "sketch.circle.center",
            Circle {
                id: &id,
                center: plane.project(center),
                radius,
            },
        )?;
        circles.push(id);
    }
    finish_sketch(&circles, centers.len())?;
    let profiles = circles
        .into_iter()
        .map(|id| json!({"curves": [id]}))
        .collect();
    Ok((sketch, plane, profiles))
}

fn create_head_points(
    face: &FacePick,
    name: &str,
    picks: &[PointPick],
    first_center: [f64; 3],
) -> Result<(u64, Vec<String>), PluginError> {
    let (sketch, plane) = create_sketch(face, name)?;
    let result = if picks.is_empty() {
        run(
            "sketch.point",
            json!({"id": "seat", "point": plane.project(first_center)}),
        )?
    } else {
        let refs: Vec<_> = picks
            .iter()
            .map(|point| json!({"sketch": point.sketch, "point": point.id}))
            .collect();
        run(
            "sketch.project",
            json!({"refs": refs, "projection_link": false}),
        )?
    };
    let points: Vec<String> = decode(
        &result["created"]["points"],
        "head_face",
        "SolidCraft could not place the head recess centers.",
    )?;
    if points.len() != picks.len().max(1) {
        return Err(invalid(
            "head_face",
            "SolidCraft could not place every head recess center.",
        ));
    }
    call(
        "sketch.constraint.fix",
        json!({"entities": points, "fixed": true}),
    )?;
    call("sketch.finish", json!({}))?;
    Ok((sketch, points))
}

fn ribs_present(
    body: &str,
    centers: &[[f64; 3]],
    plane: &Plane,
    outward: [f64; 3],
    angle: f64,
    radius: f64,
    depth: f64,
) -> Result<bool, PluginError> {
    let mut points = Vec::<[f64; 3]>::with_capacity(3 * centers.len());
    for center in centers {
        for rib in 0..3 {
            let (sin, cos) = (angle + f64::from(rib) * std::f64::consts::TAU / 3.0).sin_cos();
            points.push(std::array::from_fn(|axis| {
                center[axis] - depth * outward[axis]
                    + radius * (cos * plane.x_dir[axis] + sin * plane.y_dir[axis])
            }));
        }
    }
    let results = classify_points(body, None, &points)?;
    Ok(results.len() == points.len()
        && results
            .iter()
            .all(|point| point.class == PointClass::Inside))
}

fn shoulder_points(
    centers: &[[f64; 3]],
    plane: &Plane,
    outward: [f64; 3],
    radius: f64,
    depth: f64,
) -> Vec<[f64; 3]> {
    let directions = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    let mut points = Vec::<[f64; 3]>::with_capacity(directions.len() * centers.len());
    for center in centers {
        for (x, y) in directions {
            points.push(std::array::from_fn(|axis| {
                center[axis] - depth * outward[axis]
                    + radius * (x * plane.x_dir[axis] + y * plane.y_dir[axis])
            }));
        }
    }
    points
}

fn preset_head_diameter(settings: &Settings) -> Option<f64> {
    let size = settings.screw_size();
    match settings.head_style {
        HeadStyle::SocketHead => settings
            .system
            .socket_head_mm(size)
            .map(|(diameter, _)| diameter),
        HeadStyle::Countersunk => settings.system.countersunk_head_mm(size),
    }
}

fn dialog_head_depth(settings: &Settings) -> Result<Option<f64>, PluginError> {
    let Some(entry) = settings.face.first() else {
        return Ok(None);
    };
    let targets = settings.clearance_targets(&entry.body);
    let opening = settings.opening_diameter(!targets.is_empty())?;
    let (_, outward) = planar_face(entry, "face")?;
    let centers = resolve_centers(&settings.center, entry.point)?;
    let seat = resolve_head_seat(settings, entry, &targets, outward, &centers, opening)?;
    Ok(seat.map(|seat| seat.recess.depth))
}

fn resolve_head_seat<'a>(
    settings: &'a Settings,
    entry: &'a FacePick,
    targets: &[&str],
    outward: [f64; 3],
    centers: &[[f64; 3]],
    opening: f64,
) -> Result<Option<HeadSeat<'a>>, PluginError> {
    let selected = settings.head_face.first();
    let legacy_counterbore =
        settings.head_style == HeadStyle::SocketHead && settings.head_depth > 0.0;
    if selected.is_none() && !legacy_counterbore {
        return Ok(None);
    }
    let (face, centers) = resolve_head_face(entry, selected, targets, outward, centers)?;
    let mut recess = requested_head_dimensions(settings, opening)?;
    if recess.angle.is_none() && settings.head_depth == 0.0 {
        let mut backing = HEAD_BACKING;
        if targets.is_empty() {
            backing += settings.lead;
            if !settings.through {
                recess.depth = recess.depth.min(settings.depth - backing);
            }
        }
        recess.depth = fit_head_depth(
            &face.body,
            &centers,
            outward,
            (opening + recess.diameter) / 4.0,
            recess.depth,
            backing,
        )?;
    }
    Ok(Some(HeadSeat {
        face,
        centers,
        recess,
    }))
}

fn requested_head_dimensions(
    settings: &Settings,
    opening_diameter: f64,
) -> Result<HeadRecess, PluginError> {
    let diameter = if settings.head_diameter == 0.0 {
        let head = preset_head_diameter(settings).ok_or_else(|| {
            invalid(
                "head_diameter",
                "Enter a head recess diameter for your custom screw.",
            )
        })?;
        if head <= opening_diameter + 1e-9 {
            return Err(invalid(
                "head_diameter",
                "The selected head needs a narrower shank opening to seat correctly.",
            ));
        }
        head + HEAD_DIAMETER_ALLOWANCE
    } else {
        settings.head_diameter
    };
    if diameter <= opening_diameter + 1e-9 {
        return Err(invalid(
            "head_diameter",
            format!("Use a head recess diameter greater than {opening_diameter:.3} mm."),
        ));
    }
    if settings.head_style == HeadStyle::Countersunk {
        let angle = if settings.head_angle == 0.0 {
            settings.system.countersink_angle()
        } else {
            settings.head_angle
        };
        if !(30.0..=150.0).contains(&angle) {
            return Err(invalid(
                "head_angle",
                "Use an included countersink angle from 30° to 150°.",
            ));
        }
        let depth = (diameter - opening_diameter) / (2.0 * (angle.to_radians() / 2.0).tan());
        return Ok(HeadRecess {
            depth,
            diameter,
            angle: Some(angle),
        });
    }
    let depth = if settings.head_depth == 0.0 {
        settings
            .system
            .socket_head_mm(settings.screw_size())
            .map(|(_, height)| height + HEAD_DEPTH_ALLOWANCE)
            .ok_or_else(|| {
                invalid(
                    "head_depth",
                    "Enter a head recess depth for your custom screw.",
                )
            })?
    } else {
        settings.head_depth
    };
    Ok(HeadRecess {
        depth,
        diameter,
        angle: None,
    })
}

fn fit_head_depth(
    body: &str,
    centers: &[[f64; 3]],
    outward: [f64; 3],
    radius: f64,
    target: f64,
    backing: f64,
) -> Result<f64, PluginError> {
    let axis = if outward[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let tangent = std::array::from_fn(|i| axis[i] - dot(axis, outward) * outward[i]);
    let x_dir = tangent.map(|component| component / dot(tangent, tangent).sqrt());
    let plane = Plane {
        origin: [0.0; 3],
        x_dir,
        y_dir: cross(outward, x_dir),
    };
    let has_backing = |depth| -> Result<bool, PluginError> {
        let mut points = shoulder_points(centers, &plane, outward, radius, depth);
        points.extend(shoulder_points(
            centers,
            &plane,
            outward,
            radius,
            depth + backing,
        ));
        let results = classify_points(body, None, &points)?;
        Ok(results.len() == points.len()
            && results
                .iter()
                .all(|point| point.class == PointClass::Inside))
    };
    if target >= 0.1 {
        if has_backing(target)? {
            return Ok(target);
        }
        let (mut fits, mut too_deep) = (0.0, target);
        for _ in 0..7 {
            let depth = (fits + too_deep) / 2.0;
            if has_backing(depth)? {
                fits = depth;
            } else {
                too_deep = depth;
            }
        }
        if fits >= 0.1 {
            return Ok(fits);
        }
    }
    Err(invalid(
        "head_depth",
        "There is too little material around the shank for an automatic recess. Choose a thicker seat or enter a measured depth.",
    ))
}

fn check_head_seat(
    body: &str,
    centers: &[[f64; 3]],
    plane: &Plane,
    outward: [f64; 3],
    opening: f64,
    recess: HeadRecess,
) -> Result<(), PluginError> {
    let (points, normal_component) = if let Some(angle) = recess.angle {
        // Sample both ends of the tapered seat, clear of the trim edges.
        let near_bottom = 1.0 - (0.005 / recess.depth).min(0.1);
        let points = [0.25, near_bottom]
            .into_iter()
            .flat_map(|fraction| {
                let diameter = recess.diameter + fraction * (opening - recess.diameter);
                shoulder_points(
                    centers,
                    plane,
                    outward,
                    diameter / 2.0,
                    fraction * recess.depth,
                )
            })
            .collect::<Vec<_>>();
        (points, (angle.to_radians() / 2.0).sin())
    } else {
        (
            shoulder_points(
                centers,
                plane,
                outward,
                (opening + recess.diameter) / 4.0,
                recess.depth,
            ),
            1.0,
        )
    };
    let results = classify_points(body, None, &points)?;
    if results.len() != points.len()
        || !results.iter().all(|point| {
            point.class == PointClass::On
                && point
                    .normal
                    .is_some_and(|normal| (dot(normal, outward) - normal_component).abs() < 1e-8)
        })
    {
        return Err(invalid(
            recess.depth_field(),
            if recess.angle.is_some() {
                "Each hole needs material for the full tapered seat. Use a thicker seat or a head with a smaller diameter."
            } else {
                "Each head recess needs a flat shoulder around the shank hole. Try a shallower recess or smaller diameter."
            },
        ));
    }
    Ok(())
}

fn draw_profile(
    center: [f64; 2],
    relief: f64,
    tip: f64,
    rotation: f64,
    index: usize,
) -> Result<Vec<String>, PluginError> {
    #[derive(Serialize)]
    struct Arc<'a> {
        id: &'a str,
        start: [f64; 2],
        through: [f64; 2],
        end: [f64; 2],
    }
    // Narrow shallow ribs so the tip is always inside the chord between its ends.
    let half_width = ((relief + tip) / (2.0 * relief))
        .acos()
        .min(25_f64.to_radians());
    let spacing = std::f64::consts::TAU / 3.0;
    let point = |radius: f64, angle: f64| {
        [
            center[0] + radius * angle.cos(),
            center[1] + radius * angle.sin(),
        ]
    };
    let suffix = hole_suffix(index);
    let mut ids = Vec::with_capacity(6);
    for i in 0..3 {
        let angle = rotation + f64::from(i) * spacing;
        let arcs = [
            (
                format!("rib{}{suffix}", i + 1),
                point(relief, angle - half_width),
                point(tip, angle),
                point(relief, angle + half_width),
            ),
            (
                format!("relief{}{suffix}", i + 1),
                point(relief, angle + half_width),
                point(relief, angle + spacing / 2.0),
                point(relief, angle + spacing - half_width),
            ),
        ];
        for (id, start, through, end) in arcs {
            call(
                "sketch.arc.three_point",
                Arc {
                    id: &id,
                    start,
                    through,
                    end,
                },
            )?;
            ids.push(id);
        }
    }
    Ok(ids)
}

fn hole_suffix(index: usize) -> String {
    if index == 0 {
        String::new()
    } else {
        format!("_hole{}", index + 1)
    }
}

fn finish_sketch(ids: &[impl serde::Serialize], count: usize) -> Result<(), PluginError> {
    call(
        "sketch.constraint.fix",
        json!({"entities": ids, "fixed": true}),
    )?;
    let result = run("sketch.finish", json!({}))?;
    if result["profiles"].as_u64() != Some(count as u64) {
        if count == 1 {
            return Err(invalid(
                "size",
                "The dimensions must form one closed hole profile.",
            ));
        }
        return Err(invalid(
            "center",
            "Each hole must form a separate closed profile. Space the centers farther apart or reduce the diameter.",
        ));
    }
    Ok(())
}

fn cut_feature(command: &str, params: Value, field: &str) -> Result<u64, PluginError> {
    let feature = run(command, params)?;
    if feature["created_bodies"]
        .as_array()
        .is_some_and(|bodies| !bodies.is_empty())
    {
        return Err(invalid(field, "The cut would split a selected body."));
    }
    if feature["removed_bodies"]
        .as_array()
        .is_some_and(|bodies| !bodies.is_empty())
    {
        return Err(invalid(
            field,
            "The cut would remove a selected body entirely.",
        ));
    }
    decode(
        &feature["feature"],
        field,
        "SolidCraft did not return a cut feature.",
    )
}

fn body_volume(body: &str) -> Result<f64, PluginError> {
    let report = run("inspect.measure", json!({"bodies": [body]}))?;
    decode(
        &report["bodies"][0]["volume_mm3"],
        "face",
        "Pick a closed solid body.",
    )
}

fn run(command: &str, params: Value) -> Result<Value, PluginError> {
    read(command, params)
}

fn call(command: &str, params: impl Serialize) -> Result<String, PluginError> {
    let params = serde_json::to_string(&params)
        .map_err(|error| PluginError::Trap(format!("Invalid {command} arguments: {error}")))?;
    commands::run(command, &params)
}

fn read<T: DeserializeOwned>(command: &str, params: impl Serialize) -> Result<T, PluginError> {
    let reply = call(command, params)?;
    serde_json::from_str(&reply)
        .map_err(|error| PluginError::Trap(format!("Invalid {command} reply: {error}")))
}

fn decode<T: serde::de::DeserializeOwned>(
    value: &Value,
    field: &str,
    message: &str,
) -> Result<T, PluginError> {
    T::deserialize(value).map_err(|_| invalid(field, message))
}

fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
    PluginError::InvalidInput(FieldFailure {
        field: field.into(),
        reason: reason.into(),
    })
}

export!(Plugin);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearance_fields_follow_their_own_picks() {
        let cases = [
            (json!({}), false, false),
            (
                json!({"clearance_bodies": [{"name": "Cover"}]}),
                true,
                false,
            ),
            (
                json!({"head_face": [{"body": "Cover", "index": 0, "point": [0, 0, 4]}]}),
                false,
                true,
            ),
            (
                json!({"clearance_bodies": [], "head_face": [], "head_depth": 4.0}),
                false,
                false,
            ),
        ];
        for (values, clearance_visible, head_visible) in cases {
            let reply = <Plugin as dialog_provider::Guest>::update_fields(
                "pilot-hole".into(),
                values.to_string(),
            )
            .unwrap();
            let fields: Value = serde_json::from_str(&reply).unwrap();
            assert_eq!(fields["clearance_depth"]["visible"], clearance_visible);
            assert_eq!(fields["clearance_diameter"]["visible"], clearance_visible);
            assert_eq!(fields["head_depth"]["visible"], head_visible);
            assert_eq!(fields["head_diameter"]["visible"], head_visible);
        }
    }

    #[test]
    fn countersink_suggestions_leave_manual_settings_alone() {
        let mut values = json!({
            "clearance_bodies": [{"name": "Cover"}],
            "head_face": [{"body": "Cover", "index": 0, "point": [0, 0, 4]}],
            "head_style": "Countersunk",
        });
        let fields = |values: &Value| -> Value {
            let reply = <Plugin as dialog_provider::Guest>::update_fields(
                "pilot-hole".into(),
                values.to_string(),
            )
            .unwrap();
            serde_json::from_str(&reply).unwrap()
        };
        let auto = fields(&values);
        assert_eq!(auto["head_depth"]["visible"], false);
        assert_eq!(auto["head_angle"]["visible"], true);
        assert_eq!(auto["head_angle"]["value"], 90.0);
        assert_eq!(auto["clearance_diameter"]["value"], 3.5);
        assert!((auto["head_diameter"]["value"].as_f64().unwrap() - 7.12).abs() < 1e-9);

        values["head_angle"] = json!(100);
        values["head_diameter"] = json!(8);
        values["clearance_diameter"] = json!(4);
        let manual = fields(&values);
        for key in ["clearance_diameter", "head_angle", "head_diameter"] {
            assert!(manual[key].get("value").is_none());
        }
    }
}
