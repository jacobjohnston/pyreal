//! Routes written as `.nav` files, from the value [`crate::navfile::parse`] reads one into, so a
//! route recorded or edited in Pyreal works in VTank, UtilityBelt and RynthAi.

use pyreal_plugin_api::Value;

use crate::places::UNIT;

/// A route value's text, line ends `\r\n`.
///
/// # Errors
/// The value is not a route, or a waypoint lacks a field its kind needs.
pub fn write(route: &Value) -> Result<String, String> {
    let mut out: Vec<String> = vec!["uTank2 NAV 1.2".into()];
    let kind = route.get("kind").as_str().unwrap_or_default();
    let n = |v: &Value, what: &str| v.as_f64().ok_or_else(|| format!("{what} is not a number"));
    let i = |v: &Value, what: &str| {
        v.as_i64()
            .ok_or_else(|| format!("{what} is not a whole number"))
    };
    let s = |v: &Value, what: &str| {
        v.as_str()
            .map(|t| t.replace(['\r', '\n'], " "))
            .ok_or_else(|| format!("{what} is not text"))
    };
    match kind {
        "follow" => {
            out.push("3".into());
            out.push(s(route.get("target"), "the target")?);
            out.push(i(route.get("target_id"), "the target's id")?.to_string());
            return Ok(out.join("\r\n") + "\r\n");
        }
        "circular" => out.push("1".into()),
        "linear" => out.push("2".into()),
        "once" => out.push("4".into()),
        other => return Err(format!("{other:?} is not a route kind")),
    }
    let points = route
        .get("points")
        .as_list()
        .ok_or("a route without points")?;
    out.push(points.len().to_string());
    let num = |f: f64| format!("{f}");
    for (k, p) in points.iter().enumerate() {
        let what = format!("waypoint {}", k + 1);
        let pos = p.get("position");
        let place = |ty: i64| -> Result<Vec<String>, String> {
            Ok(vec![
                ty.to_string(),
                num(n(pos.get("ew"), &what)?),
                num(n(pos.get("ns"), &what)?),
                num(n(pos.get("z"), &what)? / UNIT),
                "0".into(),
            ])
        };
        let at = |v: &Value| -> Result<(f64, f64, f64), String> {
            Ok((
                n(v.get("ns"), &what)?,
                n(v.get("ew"), &what)?,
                n(v.get("z"), &what)? / UNIT,
            ))
        };
        let lines = match p.get("kind").as_str().unwrap_or_default() {
            "point" => place(0)?,
            "checkpoint" => place(8)?,
            "portal" if p.get("name").as_str().is_none() => {
                let mut l = place(1)?;
                l.push(i(p.get("id"), &what)?.to_string());
                l
            }
            "portal" => {
                let (ns, ew, z) = at(p.get("exit"))?;
                let tie = if p.get("tie").as_bool() == Some(true) {
                    "True"
                } else {
                    "False"
                };
                let mut l = place(6)?;
                l.extend([
                    s(p.get("name"), &what)?,
                    i(p.get("class"), &what)?.to_string(),
                    tie.into(),
                    num(ew),
                    num(ns),
                    num(z),
                ]);
                l
            }
            "recall" => {
                let mut l = place(2)?;
                l.push(i(p.get("spell"), &what)?.to_string());
                l
            }
            "pause" => {
                let mut l = place(3)?;
                l.push(i(p.get("ms"), &what)?.to_string());
                l
            }
            "chat" => {
                let mut l = place(4)?;
                l.push(s(p.get("text"), &what)?);
                l
            }
            "vendor" => {
                let mut l = place(5)?;
                l.push(i(p.get("id"), &what)?.to_string());
                l.push(s(p.get("name"), &what)?);
                l
            }
            "use_npc" => {
                let (ns, ew, z) = at(p.get("at"))?;
                let mut l = place(7)?;
                l.extend([
                    s(p.get("name"), &what)?,
                    i(p.get("class"), &what)?.to_string(),
                    "False".into(),
                    num(ew),
                    num(ns),
                    num(z),
                ]);
                l
            }
            "jump" => {
                let mut l = place(9)?;
                l.extend([
                    num(n(p.get("heading"), &what)?),
                    (if p.get("shift").as_bool() == Some(true) {
                        "True"
                    } else {
                        "False"
                    })
                    .into(),
                    num(n(p.get("ms"), &what)?),
                ]);
                l
            }
            other => return Err(format!("{what}: {other:?} is not a waypoint kind")),
        };
        out.extend(lines);
    }
    Ok(out.join("\r\n") + "\r\n")
}
