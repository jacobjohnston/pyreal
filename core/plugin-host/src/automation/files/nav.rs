//! Routes written as `.nav` files, from the value [`crate::navfile::parse`] reads one into, so a
//! route recorded or edited in Pyreal works in VTank, UtilityBelt and RynthAi. The lines are
//! RynthAi's `NavRouteParser.WriteTo`'s, numbers written as .NET writes a double, so a route read
//! and saved again is the file it was.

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
        // A follow route with no player named is written with its points, as RynthAi does.
        "follow" if route.get("target").as_str().is_none_or(str::is_empty) => {
            out.push("3".into());
        }
        "follow" => {
            out.push("3".into());
            out.push(s(route.get("target"), "the target")?);
            out.push(route.get("target_id").as_i64().unwrap_or(0).to_string());
            return Ok(out.join("\r\n") + "\r\n");
        }
        "circular" => out.push("1".into()),
        "linear" => out.push("2".into()),
        "once" => out.push("4".into()),
        other => match other.parse::<i64>() {
            // A route kind VTank never writes, kept as its number.
            Ok(k) => out.push(k.to_string()),
            Err(_) => return Err(format!("{other:?} is not a route kind")),
        },
    }
    let points = match route.get("points") {
        Value::Nil if kind == "follow" => &[][..],
        v => v.as_list().ok_or("a route without points")?,
    };
    out.push(points.len().to_string());
    let num = dotnet_number;
    for (k, p) in points.iter().enumerate() {
        let what = format!("waypoint {}", k + 1);
        let pos = p.get("position");
        let place = |ty: i64| -> Result<Vec<String>, String> {
            Ok(vec![
                ty.to_string(),
                num(n(pos.get("ew"), &what)?),
                num(n(pos.get("ns"), &what)?),
                num(height(pos, &what)?),
                "0".into(),
            ])
        };
        let at = |v: &Value| -> Result<(f64, f64, f64), String> {
            Ok((
                n(v.get("ns"), &what)?,
                n(v.get("ew"), &what)?,
                height(v, &what)?,
            ))
        };
        let tie = if p.get("tie").as_bool() == Some(true) {
            "True"
        } else {
            "False"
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
            // The format has no kind for an item's use: the chat line that uses it.
            "use_item" => {
                let mut l = place(4)?;
                l.push(format!("/mt usei {}", s(p.get("name"), &what)?));
                l
            }
            // The line as it is, leading spaces too.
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
                    tie.into(),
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

/// A place's height in map units: as the file had it (`nz`) while the height in metres is still
/// the one read with it, else the metres in map units.
fn height(place: &Value, what: &str) -> Result<f64, String> {
    let z = place
        .get("z")
        .as_f64()
        .ok_or_else(|| format!("{what} is not a number"))?;
    Ok(match place.get("nz").as_f64() {
        Some(nz) if (nz * UNIT - z).abs() < 1e-9 => nz,
        _ => z / UNIT,
    })
}

/// `f` as .NET's `double.ToString(CultureInfo.InvariantCulture)` writes it: the shortest digits
/// that read back as `f`, in scientific form ("1E-05", "1.5E+15") when the exponent is below -4
/// or 15 and above.
#[must_use]
pub fn dotnet_number(f: f64) -> String {
    if !f.is_finite() {
        return if f.is_nan() {
            "NaN".into()
        } else if f > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let sci = format!("{f:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (-4..15).contains(&exp) {
        return format!("{f}");
    }
    let sign = if exp < 0 { '-' } else { '+' };
    format!("{mantissa}E{sign}{:02}", exp.unsigned_abs())
}
