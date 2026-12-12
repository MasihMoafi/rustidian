//! Spreadsheet import and editable chart marks. Keep the numbers as entered
//! until rendering, so a failed parse or switching chart type loses no input.
use super::*;

pub(super) struct Table<'a> {
    title: &'a str,
    labels: Vec<&'a str>,
    series: Vec<(&'a str, Vec<f32>)>,
}

impl Table<'_> {
    pub(super) fn has_negative(&self) -> bool {
        self.series.iter().any(|(_, v)| v.iter().any(|n| *n < 0.))
    }
}

fn numeric(s: &str) -> Option<f32> {
    let sign = s.starts_with('-');
    let body = s.strip_prefix(['-', '+']).unwrap_or(s);
    let body = body.strip_prefix(['$', '£', '€', '¥', '₩']).unwrap_or(body);
    if s.starts_with(['-', '+']) && body.starts_with(['-', '+']) {
        return None;
    }
    let value = body
        .strip_suffix('%')
        .unwrap_or(body)
        .replace(',', "")
        .parse::<f32>()
        .ok()?;
    (value.is_finite() && value.abs() <= 1e15).then_some(if sign { -value } else { value })
}

pub(super) fn table(text: &str) -> Result<Table<'_>, String> {
    let lines: Vec<_> = text
        .split(['\n', '\r'])
        .filter(|l| !l.trim().is_empty())
        .collect();
    let first = lines.first().ok_or("Enter some data.")?;
    let separator = ['\t', ';', ',']
        .into_iter()
        .find(|&sep| {
            let count = first.matches(sep).count();
            count > 0 && lines.iter().all(|l| l.matches(sep).count() == count)
        })
        .unwrap_or('\t');
    let cells: Vec<Vec<_>> = lines
        .iter()
        .map(|l| l.split(separator).map(str::trim).collect())
        .collect();
    let n = cells[0].len();
    if cells.iter().any(|row| row.len() != n) {
        return Err("Use the same number of columns in each row.".into());
    }
    let start = usize::from(n > 1);
    let header = cells[0][start..].iter().all(|s| numeric(s).is_none());
    let rows = &cells[usize::from(header)..];
    if rows.len().max(n - start) < 2 || rows.is_empty() {
        return Err("Use at least two values.".into());
    }
    if rows.len().max(n - start) > 200
        || rows.len().min(n - start) > 12
        || rows.len() * (n - start) > 800
    {
        return Err("Use up to 12 series, 200 labels and 800 values.".into());
    }
    let heading = |i: usize| if header { cells[0][i] } else { "" };
    let values = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row[start..]
                .iter()
                .map(|s| {
                    numeric(s).ok_or_else(|| {
                        format!("Check the number in row {}.", i + 1 + usize::from(header))
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    // In a wide table each row is a series, with categories in the header.
    if n - start > rows.len() {
        return Ok(Table {
            title: if rows.len() == 1 {
                rows[0][0]
            } else {
                heading(0)
            },
            labels: (1..n).map(heading).collect(),
            series: rows
                .iter()
                .zip(values)
                .map(|(row, v)| (row[0], v))
                .collect(),
        });
    }
    Ok(Table {
        title: heading(usize::from(n == 2)),
        labels: rows
            .iter()
            .map(|row| if n > 1 { row[0] } else { "" })
            .collect(),
        series: (start..n)
            .map(|j| (heading(j), values.iter().map(|v| v[j - start]).collect()))
            .collect(),
    })
}

const COLORS: [&str; 12] = [
    "#9c36b5", "#e8590c", "#099268", "#1971c2", "#e03131", "#6741d9", "#f08c00", "#0c8599",
    "#2f9e44", "#c2255c", "#5c940d", "#495057",
];

fn path(points: Vec<Pos2>, color: &str, width: f32) -> Value {
    let mut line = new_element("line", points[0], Color32::from_gray(30), width);
    write_linear_points(&mut line, points);
    line["strokeColor"] = json!(color);
    line["roundness"] = Value::Null;
    line
}

fn mark(kind: &str, p: Pos2, size: Vec2, color: &str) -> Value {
    let mut e = new_element(kind, p, Color32::from_gray(30), 1.);
    e["width"] = json!(size.x);
    e["height"] = json!(size.y);
    e["backgroundColor"] = json!(color);
    if color != "transparent" {
        e["strokeColor"] = json!(color);
    }
    e["roundness"] = Value::Null;
    e
}

fn legend(ctx: &egui::Context, t: &Table<'_>, center: Pos2, out: &mut Vec<Value>) {
    let mut items = Vec::new();
    let mut x = 24.;
    for (i, (name, _)) in t.series.iter().enumerate() {
        let fallback = format!("Series {}", i + 1);
        let mut swatch = mark(
            "rectangle",
            egui::pos2(x, -10.),
            Vec2::splat(20.),
            COLORS[i],
        );
        swatch["roundness"] = json!({"type":2});
        items.push(swatch);
        let mut text = styled_label(
            ctx,
            if name.is_empty() { &fallback } else { name },
            Pos2::ZERO,
            7,
            28,
        );
        text["x"] = json!(x + 32.);
        x += 56. + number(&text, "width");
        items.push(text);
    }
    let left = center.x - x / 2.;
    let mut frame = mark(
        "rectangle",
        egui::pos2(left, center.y - 28.1),
        egui::vec2(x, 56.2),
        "transparent",
    );
    frame["roundness"] = json!({"type":2});
    out.push(frame);
    for mut item in items {
        item["x"] = json!(left + number(&item, "x"));
        item["y"] = json!(center.y + number(&item, "y"));
        out.push(item);
    }
}

fn heading(ctx: &egui::Context, title: &str, center: Pos2, out: &mut Vec<Value>) {
    if !title.is_empty() {
        let mut text = styled_label(ctx, title, center, 7, 36);
        text["verticalAlign"] = json!("middle");
        out.push(text);
    }
}

fn radar(ctx: &egui::Context, t: &Table<'_>, max: f32) -> Result<Vec<Value>, String> {
    let n = t.labels.len();
    if n < 3 {
        return Err("A radar chart needs at least three categories.".into());
    }
    let mut out = vec![];
    heading(ctx, t.title, egui::pos2(0., -226.7), &mut out);
    let axes: Vec<_> = (0..n)
        .map(|i| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / n as f32).sin_cos();
            egui::vec2(s, -c)
        })
        .collect();
    for (&axis, &name) in axes.iter().zip(&t.labels) {
        if !name.is_empty() {
            out.push(styled_label(ctx, name, (axis * 172.).to_pos2(), 5, 16));
        }
    }
    for &axis in &axes {
        let mut spoke = path(vec![Pos2::ZERO, (axis * 128.).to_pos2()], "#1e1e1e", 1.);
        spoke["opacity"] = json!(10);
        out.push(spoke);
    }
    let min = t.series[0]
        .1
        .iter()
        .copied()
        .filter(|v| *v > 0.)
        .fold(f32::INFINITY, f32::min);
    let log = t.series.len() == 1 && max / min >= 100.;
    for (i, (_, values)) in t.series.iter().enumerate() {
        let mut points: Vec<_> = axes
            .iter()
            .zip(values)
            .map(|(&axis, v)| {
                let v = v.max(0.);
                let ratio = if log {
                    v.ln_1p() / max.ln_1p()
                } else {
                    v / max
                };
                (axis * (128. * ratio)).to_pos2()
            })
            .collect();
        points.push(points[0]);
        let mut polygon = path(points, COLORS[i], 2.);
        polygon["polygon"] = json!(true);
        out.push(polygon);
    }
    if t.series.len() > 1 {
        legend(ctx, t, egui::pos2(0., 222.1), &mut out);
    }
    Ok(out)
}

pub(super) fn chart(ctx: &egui::Context, t: &Table<'_>, kind: Kind) -> Result<Vec<Value>, String> {
    let count = t.series.len();
    let max = t
        .series
        .iter()
        .flat_map(|(_, v)| v.iter().copied())
        .fold(0., f32::max);
    if max == 0. {
        return Err("Include at least one positive value.".into());
    }
    if kind == Kind::Radar {
        return radar(ctx, t, max);
    }
    let bar = kind == Kind::Bar;
    let (height, base) = if bar { (304., 44.) } else { (320., 48.) };
    let slot = base + (22. * (count - 1) as f32).min(66.);
    let width = (slot + 14.) * t.labels.len() as f32 + 14.;
    let center = |i: usize| 7. + (slot + 14.) * (i as f32 + 0.5);
    let y = |v: f32| height * (1. - v.max(0.) / max);
    let mut out = vec![];
    heading(ctx, t.title, egui::pos2(width / 2., -34.), &mut out);
    for (i, key) in t.labels.iter().enumerate() {
        if key.is_empty() {
            continue;
        }
        let mut caption = styled_label(ctx, key, egui::pos2(center(i), height + 31.), 5, 16);
        caption["angle"] = json!(5.87);
        out.push(caption);
    }
    for v in [0., max] {
        let mut tick = label(ctx, &v.to_string(), egui::pos2(-24., y(v)));
        tick["x"] = json!(-number(&tick, "width") - 14.);
        tick["textAlign"] = json!("right");
        out.push(tick);
    }
    let origin = egui::pos2(0., height + 14.);
    out.push(path(
        vec![origin, egui::pos2(width, origin.y)],
        "#1e1e1e",
        1.,
    ));
    out.push(path(vec![origin, egui::pos2(0., -14.)], "#1e1e1e", 1.));
    let guide = |a, b| {
        let mut line = path(vec![a, b], "#1e1e1e", 1.);
        line["strokeStyle"] = json!("dotted");
        line["opacity"] = json!(10);
        line
    };
    out.push(guide(Pos2::ZERO, egui::pos2(width, 0.)));
    for e in &mut out {
        e["strokeWidth"] = json!(1);
        e["fillStyle"] = json!("hachure");
    }
    if bar {
        let gap = (14 / (count + 1)).max(1) as f32;
        let w = (slot - gap * (count - 1) as f32) / count as f32;
        for i in 0..t.labels.len() {
            let left = center(i) - slot / 2.;
            for (j, (_, values)) in t.series.iter().enumerate() {
                let top = y(values[i]);
                let mut rect = mark(
                    "rectangle",
                    egui::pos2(left + j as f32 * (w + gap), top),
                    egui::vec2(w, height - top),
                    COLORS[j],
                );
                if count == 1 {
                    rect["backgroundColor"] = json!("#099268");
                    rect["strokeColor"] = json!("#1e1e1e");
                    rect["fillStyle"] = json!("hachure");
                }
                out.push(rect);
            }
        }
    } else {
        let mut dots = vec![];
        for (j, (_, values)) in t.series.iter().enumerate() {
            let points: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, &v)| egui::pos2(center(i), y(v)))
                .collect();
            for p in &points {
                let mut dot = mark("ellipse", *p - Vec2::splat(7.), Vec2::splat(14.), COLORS[j]);
                dot["strokeWidth"] = json!(2);
                dots.push(dot);
            }
            out.push(path(points, COLORS[j], 2.));
        }
        for i in 0..t.labels.len() {
            let highest = t.series.iter().map(|(_, v)| v[i]).fold(0., f32::max);
            out.push(guide(
                egui::pos2(center(i), y(highest) - 7.),
                egui::pos2(center(i), height + 14.),
            ));
        }
        out.extend(dots);
    }
    if count > 1 {
        legend(ctx, t, egui::pos2(width / 2., height + 87.1), &mut out);
    }
    Ok(out)
}
