wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

use std::collections::{BTreeMap, btree_map::Entry};
use std::num::NonZeroU32;

use craft::plugin::commands;
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::entry::Guest;
use serde::Deserialize;
use serde_json::{Value, json};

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
            head_depth: 0.0,
            head_diameter: 0.0,
            head_face: Vec::new(),
            lead: 0.6,
            rotation: 0.0,
        }
    }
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
struct Plane {
    origin: [f64; 3],
    x_dir: [f64; 3],
    y_dir: [f64; 3],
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

fn cut_pilot_holes(settings: &Settings) -> Result<Value, PluginError> {
    let [pick] = settings.face.as_slice() else {
        return Err(invalid("face", "Pick one flat face on the body to cut."));
    };
    let label = settings
        .size
        .as_deref()
        .unwrap_or(settings.system.default_size());
    let (relief_diameter, tip_diameter) = if label == "Custom" {
        (settings.relief_diameter, settings.tip_diameter)
    } else {
        let (diameter, pitch) = settings.system.dimensions_mm(label).ok_or_else(|| {
            invalid(
                "size",
                "Choose a screw size from the selected thread system.",
            )
        })?;
        let tip = match label {
            "M3" => 2.4,
            "M4" => 3.2,
            "M5" => 4.0,
            _ => diameter - 1.1 * pitch,
        };
        (diameter + 0.2 + settings.fit, tip + settings.fit)
    };
    if relief_diameter - tip_diameter < 0.1 - 1e-9 {
        return Err(invalid(
            "tip_diameter",
            "The rib-tip diameter must be at least 0.10 mm smaller than the relief diameter.",
        ));
    }
    let clearance_depth = settings.clearance_depth;
    let clearance_bodies: Vec<_> = settings
        .clearance_bodies
        .iter()
        .map(|body| body.name.as_str())
        .collect();
    if clearance_bodies.contains(&pick.body.as_str()) {
        return Err(invalid(
            "clearance_bodies",
            "Pick separate bodies above the entry face for the upward clearance cut.",
        ));
    }
    let inward_clearance = clearance_depth > 0.0;
    let outward_clearance = !clearance_bodies.is_empty();
    let head_depth = settings.head_depth;
    let head_in_pilot_body = head_depth > 0.0 && !outward_clearance;
    let head_sets_lead_start = head_in_pilot_body && head_depth > clearance_depth;
    let lead_start = if head_sets_lead_start {
        head_depth
    } else {
        clearance_depth
    };
    let rib_start = lead_start + settings.lead;
    if !settings.through && rib_start >= settings.depth {
        return Err(if head_sets_lead_start {
            invalid(
                "head_depth",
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
    let clearance_diameter = if !inward_clearance && !outward_clearance {
        0.0
    } else if settings.clearance_diameter == 0.0 {
        relief_diameter + 0.3
    } else {
        if settings.clearance_diameter < relief_diameter - 1e-9 {
            return Err(invalid(
                "clearance_diameter",
                format!(
                    "Use a clearance diameter of at least {relief_diameter:.3} mm to cover the pilot hole."
                ),
            ));
        }
        settings.clearance_diameter
    };
    let opening_diameter = clearance_diameter.max(relief_diameter);
    let head_diameter = if head_depth > 0.0 {
        if settings.head_diameter <= opening_diameter + 1e-9 {
            return Err(invalid(
                "head_diameter",
                format!("Use a head recess diameter greater than {opening_diameter:.3} mm."),
            ));
        }
        settings.head_diameter
    } else {
        0.0
    };

    let (face_name, outward) = planar_face(pick, "face")?;
    let centers = resolve_centers(&settings.center, pick.point)?;
    if !points_on_face(&pick.body, &face_name, &centers) {
        return Err(invalid(
            "center",
            "Place every hole center on the selected face, in solid material.",
        ));
    }
    let head_seat = if head_depth > 0.0 {
        Some(resolve_head_face(
            pick,
            settings.head_face.first(),
            &clearance_bodies,
            outward,
            &centers,
        )?)
    } else {
        None
    };
    let before = body_volume(&pick.body)?;
    let (profile, plane) = create_sketch(pick, &format!("{label} pilot profile"))?;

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
            &format!("{label} lead-in profile"),
            &centers,
            relief,
        )?)
    } else {
        None
    };
    let clearance = if inward_clearance || outward_clearance {
        Some(circle_sketch(
            pick,
            &format!("{label} bolt clearance profile"),
            &centers,
            clearance_diameter / 2.0,
        )?)
    } else {
        None
    };

    if let Some((seat, seat_centers)) = &head_seat {
        let (sketch, points) = create_head_points(
            seat,
            &format!("{label} head recess centers"),
            &settings.center,
            seat_centers[0],
        )?;
        // Start the recess on the intact face before the shank and pilot open it.
        cut_feature(
            "solid.hole",
            json!({
                "sketch": sketch, "points": points, "type": "simple",
                "name": format!("{label} bolt head recess"), "targets": [seat.body],
                "diameter": head_diameter, "depth": format!("{head_depth} mm"),
            }),
            "head_depth",
        )?;
    }

    let mut cut = json!({
        "sketch": profile,
        "profiles": profiles.iter().map(|curves| json!({"curves": curves})).collect::<Vec<_>>(),
        "name": if count == 1 { format!("{label} self-forming pilot hole") } else { format!("{label} self-forming pilot holes") },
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
    if let Some((sketch, cut_plane, profiles)) = clearance {
        let inward = cut_plane.inward(outward);
        if inward_clearance {
            cut_feature(
                "solid.extrude",
                json!({
                    "sketch": sketch, "name": format!("{label} bolt clearance"), "operation": "cut",
                    "profiles": profiles, "direction": inward,
                    "distance": format!("{clearance_depth} mm"), "targets": [pick.body],
                }),
                "face",
            )?;
        }
        if outward_clearance {
            let direction = if inward == "negative" {
                "positive"
            } else {
                "negative"
            };
            cut_feature(
                "solid.extrude",
                json!({
                    "sketch": sketch, "name": format!("{label} bolt clearance above"), "operation": "cut",
                    "profiles": profiles, "direction": direction,
                    "through_all": true, "targets": clearance_bodies,
                }),
                "clearance_bodies",
            )?;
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
        cut_feature(
            "solid.extrude",
            json!({
                "sketch": sketch, "name": format!("{label} screw lead-in"), "operation": "cut",
                "profiles": profiles, "direction": direction, "distance": format!("{} mm", settings.lead),
                "start_offset": format!("{offset} mm"), "taper": taper, "targets": [pick.body],
            }),
            "face",
        )?;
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
                    "head_depth"
                } else {
                    "clearance_depth"
                },
                "Each hole needs solid material for all three ribs below the clearance and lead-in.",
            ));
        }
    }
    if let Some((seat, seat_centers)) = &head_seat {
        check_head_seat(
            &seat.body,
            seat_centers,
            &plane,
            outward,
            (opening_diameter + head_diameter) / 4.0,
            head_depth,
        )?;
    }
    if body_volume(&pick.body)? >= before - 1e-6 {
        return Err(invalid(
            "face",
            "The hole did not remove material from the selected body.",
        ));
    }
    Ok(json!({
        "body": pick.body, "feature": feature["feature"], "size": label,
        "relief_diameter_mm": relief_diameter, "rib_tip_diameter_mm": tip_diameter, "through": settings.through,
        "clearance_depth_mm": clearance_depth, "clearance_diameter_mm": clearance_diameter,
        "head_depth_mm": head_depth, "head_diameter_mm": head_diameter,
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
            Entry::Vacant(entry) => {
                entry.insert(run("sketch.inspect", json!({"sketch": point.sketch}))?)
            }
        };
        let world = sketch["points"]
            .as_array()
            .and_then(|points| points.iter().find(|p| p["id"].as_str() == Some(&point.id)))
            .map(|point| &point["world"])
            .unwrap_or(&Value::Null);
        let center: [f64; 3] = decode(
            world,
            "center",
            "Pick existing 2D sketch points on the entry face.",
        )?;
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
        let x = self.x_dir;
        let y = self.y_dir;
        let normal = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        if dot(normal, outward) > 0.0 {
            "negative"
        } else {
            "positive"
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn planar_face(pick: &FacePick, field: &str) -> Result<(String, [f64; 3]), PluginError> {
    let faces = run("model.faces", json!({"body": pick.body}))?;
    let face = faces["faces"]
        .as_array()
        .and_then(|faces| {
            faces
                .iter()
                .find(|face| face["index"].as_u64() == Some(pick.index))
        })
        .ok_or_else(|| invalid(field, "Pick the face again."))?;
    let name = decode(&face["name"], field, "Pick the face again.")?;
    let normal = decode(
        &face["plane_normal"],
        field,
        "Pick a flat face for the hole.",
    )?;
    Ok((name, normal))
}

fn points_on_face(body: &str, face: &str, centers: &[[f64; 3]]) -> bool {
    run(
        "inspect.classify_points",
        json!({"body": body, "face": face, "points": centers}),
    )
    .is_ok_and(|classifications| {
        classifications["results"]
            .as_array()
            .is_some_and(|results| {
                results.len() == centers.len()
                    && results
                        .iter()
                        .all(|point| point["class"] == "on" && point["face"] == face)
            })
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
    let sketch = run("sketch.inspect", json!({"sketch": id}))?;
    Ok((
        id,
        decode(
            &sketch["world_plane"],
            "face",
            "SolidCraft did not return the sketch plane.",
        )?,
    ))
}

fn circle_sketch(
    pick: &FacePick,
    name: &str,
    centers: &[[f64; 3]],
    radius: f64,
) -> Result<(u64, Plane, Vec<Value>), PluginError> {
    let (sketch, plane) = create_sketch(pick, name)?;
    let mut circles = Vec::with_capacity(centers.len());
    for (index, &center) in centers.iter().enumerate() {
        let id = format!("mouth{}", hole_suffix(index));
        run(
            "sketch.circle.center",
            json!({"id": id, "center": plane.project(center), "radius": radius}),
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
    run(
        "sketch.constraint.fix",
        json!({"entities": points, "fixed": true}),
    )?;
    run("sketch.finish", json!({}))?;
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
    let report = run(
        "inspect.classify_points",
        json!({"body": body, "points": points}),
    )?;
    Ok(report["results"].as_array().is_some_and(|results| {
        results.len() == points.len() && results.iter().all(|point| point["class"] == "inside")
    }))
}

fn check_head_seat(
    body: &str,
    centers: &[[f64; 3]],
    plane: &Plane,
    outward: [f64; 3],
    radius: f64,
    depth: f64,
) -> Result<(), PluginError> {
    // Check the annular floor between the head pocket and shank opening.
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
    let report = run(
        "inspect.classify_points",
        json!({"body": body, "points": points}),
    )?;
    if !report["results"].as_array().is_some_and(|results| {
        results.len() == points.len()
            && results.iter().all(|point| {
                point["class"] == "on"
                    && serde_json::from_value::<[f64; 3]>(point["normal"].clone())
                        .is_ok_and(|normal| dot(normal, outward) > 1.0 - 1e-9)
            })
    }) {
        return Err(invalid(
            "head_depth",
            "Each head recess needs a flat shoulder around the shank hole. Try a shallower recess or smaller diameter.",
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
            run(
                "sketch.arc.three_point",
                json!({"id": id, "start": start, "through": through, "end": end}),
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
    run(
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

fn cut_feature(command: &str, params: Value, field: &str) -> Result<Value, PluginError> {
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
    Ok(feature)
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
    let reply = commands::run(command, &params.to_string())?;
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
