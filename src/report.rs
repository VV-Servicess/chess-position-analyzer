//! Move-quality classification and exportable analysis reports.
//!
//! The classification follows the usual win-percentage-loss thresholds
//! (inaccuracy ≥ 10, mistake ≥ 20, blunder ≥ 30 percentage points). Reports
//! can be rendered as Markdown or as a self-contained HTML page including an
//! inline SVG evaluation graph, key moments, mistakes, engine lines and notes.

use crate::graph::{evaluation_value, GraphData};
use crate::score::Score;

/// Classification of a single move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveQuality {
    Inaccuracy,
    Mistake,
    Blunder,
}

impl MoveQuality {
    /// Classify a win-percentage loss for the side that moved.
    pub fn from_win_loss(loss: f64) -> Option<Self> {
        if loss >= 30.0 {
            Some(MoveQuality::Blunder)
        } else if loss >= 20.0 {
            Some(MoveQuality::Mistake)
        } else if loss >= 10.0 {
            Some(MoveQuality::Inaccuracy)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MoveQuality::Inaccuracy => "Inaccuracy",
            MoveQuality::Mistake => "Mistake",
            MoveQuality::Blunder => "Blunder",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            MoveQuality::Inaccuracy => "?!",
            MoveQuality::Mistake => "?",
            MoveQuality::Blunder => "??",
        }
    }

    /// CSS colour used in the graph and HTML report.
    pub fn color(self) -> &'static str {
        match self {
            MoveQuality::Inaccuracy => "#e0b341",
            MoveQuality::Mistake => "#e07b39",
            MoveQuality::Blunder => "#e05252",
        }
    }
}

/// Expected score percentage (0..=100) for White given centipawns.
pub fn win_percent(cp: f64) -> f64 {
    100.0 / (1.0 + (-0.00368208 * cp).exp())
}

/// Map a score to White's centipawn equivalent, saturating mates.
pub fn white_cp(score: Score) -> f64 {
    match score {
        Score::Cp(cp) => (cp as f64).clamp(-2000.0, 2000.0),
        Score::Mate(n) if n > 0 => 2000.0,
        Score::Mate(_) => -2000.0,
    }
}

/// Per-move accuracy formula from the win-percentage loss.
pub fn move_accuracy(win_loss: f64) -> f64 {
    (103.1668 * (-0.04354 * win_loss.max(0.0)).exp() - 3.1669).clamp(0.0, 100.0)
}

/// Assessment of one played move (from the mover's perspective).
#[derive(Debug, Clone, PartialEq)]
pub struct MoveAssessment {
    /// 0-based index of the move in the line (ply before the move).
    pub index: usize,
    pub san: String,
    pub side_white: bool,
    pub quality: Option<MoveQuality>,
    /// Centipawn loss for the side that moved.
    pub loss_cp: f64,
    /// Win-percentage loss for the side that moved.
    pub win_loss: f64,
    /// Mover's expected score before the move (0..=100), if available.
    pub win_before: Option<f64>,
    /// Mover's expected score after the move (0..=100), if available.
    pub win_after: Option<f64>,
    /// Engine's preferred move at the position before the move.
    pub best_move: Option<String>,
}

impl MoveAssessment {
    /// True when the engine preferred a different move and this move was at
    /// least an inaccuracy.
    pub fn better_move(&self) -> Option<&str> {
        let best = self.best_move.as_deref()?;
        if self.quality.is_some() && !best.is_empty() && best != self.san {
            Some(best)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MoveStats {
    pub count: usize,
    pub inaccuracies: usize,
    pub mistakes: usize,
    pub blunders: usize,
    /// Average centipawn loss.
    pub acpl: f64,
    /// Average move accuracy (0..=100).
    pub accuracy: f64,
}

impl Default for MoveStats {
    fn default() -> Self {
        Self {
            count: 0,
            inaccuracies: 0,
            mistakes: 0,
            blunders: 0,
            acpl: 0.0,
            accuracy: 0.0,
        }
    }
}

/// Complete move-quality report derived from the evaluation graph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GameReport {
    pub moves: Vec<MoveAssessment>,
    pub white: MoveStats,
    pub black: MoveStats,
    /// Indices into `moves` of the largest swings, most severe first.
    pub key_moments: Vec<usize>,
}

impl GameReport {
    /// Build the report from the mainline SAN moves and the evaluation graph.
    pub fn build(sans: &[String], graph: &GraphData) -> Self {
        let total = graph
            .total_plies()
            .min(graph.scores.len().saturating_sub(1));
        let mut moves = Vec::with_capacity(total);
        for index in 0..total {
            let san = sans
                .get(index)
                .cloned()
                .unwrap_or_else(|| format!("#{}", index + 1));
            let side_white = graph.white_to_move.get(index).copied().unwrap_or(true);
            let best_move = graph.best_moves.get(index).cloned().flatten();

            let mut assessment = MoveAssessment {
                index,
                san,
                side_white,
                quality: None,
                loss_cp: 0.0,
                win_loss: 0.0,
                win_before: None,
                win_after: None,
                best_move,
            };

            if let (Some(before_score), Some(after_score)) =
                (graph.white_score(index), graph.white_score(index + 1))
            {
                let before_cp = white_cp(before_score);
                let after_cp = white_cp(after_score);
                let (before_mover, after_mover) = if side_white {
                    (before_cp, after_cp)
                } else {
                    (-before_cp, -after_cp)
                };
                let (win_before, win_after) = if side_white {
                    (win_percent(before_cp), win_percent(after_cp))
                } else {
                    (
                        100.0 - win_percent(before_cp),
                        100.0 - win_percent(after_cp),
                    )
                };
                let win_loss = (win_before - win_after).max(0.0);
                assessment.loss_cp = (before_mover - after_mover).max(0.0);
                assessment.win_loss = win_loss;
                assessment.win_before = Some(win_before);
                assessment.win_after = Some(win_after);
                assessment.quality = MoveQuality::from_win_loss(win_loss);
            }
            moves.push(assessment);
        }

        let summarize = |white_side: bool| -> MoveStats {
            let mut stats = MoveStats::default();
            let mut cp_sum = 0.0;
            let mut cp_count = 0usize;
            let mut acc_sum = 0.0;
            let mut acc_count = 0usize;
            for mv in moves.iter().filter(|mv| mv.side_white == white_side) {
                stats.count += 1;
                match mv.quality {
                    Some(MoveQuality::Inaccuracy) => stats.inaccuracies += 1,
                    Some(MoveQuality::Mistake) => stats.mistakes += 1,
                    Some(MoveQuality::Blunder) => stats.blunders += 1,
                    None => {}
                }
                if mv.win_before.is_some() && mv.win_after.is_some() {
                    cp_sum += mv.loss_cp;
                    cp_count += 1;
                    acc_sum += move_accuracy(mv.win_loss);
                    acc_count += 1;
                }
            }
            if cp_count > 0 {
                stats.acpl = cp_sum / cp_count as f64;
            }
            if acc_count > 0 {
                stats.accuracy = acc_sum / acc_count as f64;
            }
            stats
        };

        let white = summarize(true);
        let black = summarize(false);

        let mut ranked: Vec<usize> = moves
            .iter()
            .enumerate()
            .filter(|(_, mv)| mv.quality.is_some())
            .map(|(i, _)| i)
            .collect();
        ranked.sort_by(|&a, &b| {
            moves[b]
                .win_loss
                .partial_cmp(&moves[a].win_loss)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ranked.truncate(5);

        Self {
            moves,
            white,
            black,
            key_moments: ranked,
        }
    }

    /// All moves at least as severe as `MoveQuality::Inaccuracy`, worst first.
    pub fn mistakes(&self) -> Vec<&MoveAssessment> {
        let mut list: Vec<&MoveAssessment> = self
            .moves
            .iter()
            .filter(|mv| mv.quality.is_some())
            .collect();
        list.sort_by(|a, b| {
            b.win_loss
                .partial_cmp(&a.win_loss)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        list
    }

    /// Total number of flagged mistakes (inaccuracies + mistakes + blunders).
    pub fn flagged_count(&self) -> usize {
        self.white.inaccuracies
            + self.white.mistakes
            + self.white.blunders
            + self.black.inaccuracies
            + self.black.mistakes
            + self.black.blunders
    }
}

/// Input for [`render_markdown`] and [`render_html`].
pub struct ReportInput<'a> {
    pub headers: &'a [(String, String)],
    pub start_fen: &'a str,
    pub sans: &'a [String],
    pub graph: Option<&'a GraphData>,
    pub report: Option<&'a GameReport>,
    pub notes: &'a [(String, String)],
    pub engine_lines: &'a [String],
    pub generated: &'a str,
}

fn header_value<'a>(headers: &'a [(String, String)], key: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.trim().is_empty())
}

fn game_title(headers: &[(String, String)]) -> String {
    let white = header_value(headers, "White").filter(|v| *v != "?");
    let black = header_value(headers, "Black").filter(|v| *v != "?");
    match (white, black) {
        (Some(w), Some(b)) => format!("{w} - {b}"),
        _ => header_value(headers, "Event")
            .filter(|v| *v != "?")
            .unwrap_or("Analysis report")
            .to_owned(),
    }
}

/// Move number and side for a 0-based move index, honouring a custom start FEN.
pub fn move_numbering(start_fen: &str, index: usize) -> (u32, bool) {
    let tokens: Vec<&str> = start_fen.split_whitespace().collect();
    let start_white = tokens.get(1).is_none_or(|s| *s != "b");
    let start_fullmove = tokens
        .last()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1);
    let index = index as u32;
    let white = if start_white {
        index.is_multiple_of(2)
    } else {
        !index.is_multiple_of(2)
    };
    let number = if start_white {
        start_fullmove + index / 2
    } else {
        start_fullmove + index.div_ceil(2)
    };
    (number, white)
}

/// Human label such as `12. Nf3??` or `12... c5`.
pub fn move_label(
    start_fen: &str,
    index: usize,
    san: &str,
    quality: Option<MoveQuality>,
) -> String {
    let (number, white) = move_numbering(start_fen, index);
    let dots = if white { "." } else { "..." };
    let suffix = quality.map(|q| q.symbol()).unwrap_or("");
    format!("{number}{dots} {san}{suffix}")
}

fn svg_graph(graph: &GraphData, report: Option<&GameReport>, width: f32, height: f32) -> String {
    let left = 36.0;
    let right = 12.0;
    let top = 12.0;
    let bottom = 18.0;
    let plot_w = (width - left - right).max(1.0);
    let plot_h = (height - top - bottom).max(1.0);
    let mid = top + plot_h / 2.0;
    let total = graph.total_plies();

    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{height:.0}\" viewBox=\"0 0 {width:.0} {height:.0}\" role=\"img\" aria-label=\"Evaluation graph\">"
    ));
    svg.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{width:.0}\" height=\"{height:.0}\" rx=\"6\" fill=\"#1f1f26\"/>"
    ));
    svg.push_str(&format!(
        "<line x1=\"{left:.1}\" y1=\"{mid:.1}\" x2=\"{:.1}\" y2=\"{mid:.1}\" stroke=\"#444455\" stroke-width=\"1\"/>",
        width - right
    ));
    svg.push_str(&format!(
        "<text x=\"6\" y=\"{:.1}\" fill=\"#9b9baa\" font-size=\"10\" font-family=\"sans-serif\">White</text>",
        top + 10.0
    ));
    svg.push_str(&format!(
        "<text x=\"6\" y=\"{:.1}\" fill=\"#9b9baa\" font-size=\"10\" font-family=\"sans-serif\">Black</text>",
        height - 4.0
    ));

    let point = |ply: usize, score: Score| -> (f32, f32) {
        let x = if total == 0 {
            left + plot_w / 2.0
        } else {
            left + (ply as f32 / total as f32) * plot_w
        };
        let y = mid - evaluation_value(score) * (plot_h / 2.0);
        (x, y)
    };

    let mut segment: Vec<(f32, f32)> = Vec::new();
    let flush = |segment: &mut Vec<(f32, f32)>, svg: &mut String| {
        if segment.len() >= 2 {
            let points = segment
                .iter()
                .map(|(x, y)| format!("{x:.1},{y:.1}"))
                .collect::<Vec<_>>()
                .join(" ");
            svg.push_str(&format!(
                "<polyline fill=\"none\" stroke=\"#5aa9ff\" stroke-width=\"2\" points=\"{points}\"/>"
            ));
        }
        segment.clear();
    };
    for ply in 0..=total {
        match graph.white_score(ply) {
            Some(score) => segment.push(point(ply, score)),
            None => flush(&mut segment, &mut svg),
        }
    }
    flush(&mut segment, &mut svg);

    if let Some(report) = report {
        for mv in &report.moves {
            let Some(quality) = mv.quality else { continue };
            let ply = mv.index + 1;
            let Some(score) = graph.white_score(ply) else {
                continue;
            };
            let (x, y) = point(ply, score);
            svg.push_str(&format!(
                "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"3.2\" fill=\"{}\"/>",
                quality.color()
            ));
        }
    }
    svg.push_str("</svg>");
    svg
}

fn side_line(name: &str, stats: &MoveStats) -> String {
    if stats.count == 0 {
        return format!("- **{name}**: no moves");
    }
    format!(
        "- **{name}**: accuracy {:.1}% · ACPL {:.1} cp · {} inaccuracy(ies), {} mistake(s), {} blunder(s) ({})",
        stats.accuracy,
        stats.acpl,
        stats.inaccuracies,
        stats.mistakes,
        stats.blunders,
        stats.count
    )
}

fn md_escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// Render a Markdown analysis report.
pub fn render_markdown(input: &ReportInput<'_>) -> String {
    let title = game_title(input.headers);
    let mut out = String::new();
    out.push_str(&format!("# Chess analysis report — {title}\n\n"));
    out.push_str(&format!("_Generated {}_\n\n", input.generated));

    out.push_str("## Game\n\n");
    if input.headers.is_empty() {
        out.push_str("_No PGN headers were supplied._\n\n");
    } else {
        out.push_str("| Tag | Value |\n| --- | --- |\n");
        for (key, value) in input.headers {
            out.push_str(&format!(
                "| {} | {} |\n",
                md_escape_cell(key),
                md_escape_cell(value)
            ));
        }
        out.push('\n');
    }
    out.push_str(&format!("- Starting FEN: `{}`\n", input.start_fen.trim()));
    out.push_str(&format!("- Moves: {}\n\n", input.sans.len()));

    out.push_str("### Moves\n\n");
    if input.sans.is_empty() {
        out.push_str("_No moves recorded._\n\n");
    } else {
        let labels: Vec<String> = input
            .sans
            .iter()
            .enumerate()
            .map(|(index, san)| {
                move_label(
                    input.start_fen,
                    index,
                    san,
                    input
                        .report
                        .and_then(|report| report.moves.get(index))
                        .and_then(|mv| mv.quality),
                )
            })
            .collect();
        out.push_str(&labels.join(" "));
        out.push_str("\n\n");
    }

    if let (Some(graph), Some(report)) = (input.graph, input.report) {
        out.push_str("## Evaluation summary\n\n");
        out.push_str(&side_line("White", &report.white));
        out.push('\n');
        out.push_str(&side_line("Black", &report.black));
        out.push_str("\n\n");
        out.push_str(&format!(
            "Evaluated to depth {} · {} of {} positions scored.\n\n",
            graph.depth,
            graph.scores.iter().filter(|s| s.is_some()).count(),
            graph.scores.len()
        ));
        out.push_str("### Evaluation graph\n\n");
        out.push_str(&svg_graph(graph, Some(report), 680.0, 200.0));
        out.push_str("\n\n");

        out.push_str("### Key moments\n\n");
        if report.key_moments.is_empty() {
            out.push_str("No large swings were detected.\n\n");
        } else {
            for &index in &report.key_moments {
                let mv = &report.moves[index];
                let quality = mv.quality.unwrap();
                let side = if mv.side_white { "White" } else { "Black" };
                out.push_str(&format!(
                    "- **{}** ({side}) — {}: lost {:.1}% win probability / {:.0} cp",
                    move_label(input.start_fen, mv.index, &mv.san, mv.quality),
                    quality.label(),
                    mv.win_loss,
                    mv.loss_cp
                ));
                if let Some(best) = mv.better_move() {
                    out.push_str(&format!("; best was **{best}**"));
                }
                out.push_str(".\n");
            }
            out.push('\n');
        }

        out.push_str("### Mistake summary\n\n");
        let mistakes = report.mistakes();
        if mistakes.is_empty() {
            out.push_str("No inaccuracies, mistakes or blunders were flagged.\n\n");
        } else {
            out.push_str("| Move | Side | Verdict | Win loss | Cp loss | Best move |\n| --- | --- | --- | --- | --- | --- |\n");
            for mv in mistakes {
                let quality = mv.quality.unwrap();
                let label = move_label(input.start_fen, mv.index, &mv.san, mv.quality);
                out.push_str(&format!(
                    "| {} | {} | {} | {:.1}% | {:.0} | {} |\n",
                    label,
                    if mv.side_white { "White" } else { "Black" },
                    quality.label(),
                    mv.win_loss,
                    mv.loss_cp,
                    mv.better_move().unwrap_or("—")
                ));
            }
            out.push('\n');
        }
    } else {
        out.push_str("## Evaluation summary\n\n_No game evaluation graph was available._\n\n");
    }

    out.push_str("## Engine lines\n\n");
    if input.engine_lines.is_empty() {
        out.push_str("_No engine lines were recorded._\n\n");
    } else {
        out.push_str("```text\n");
        for line in input.engine_lines {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("```\n\n");
    }

    out.push_str("## Saved notes\n\n");
    if input.notes.is_empty() {
        out.push_str("_No saved notes for positions in this report._\n");
    } else {
        for (fen, note) in input.notes {
            let text = note.trim().replace(['\r', '\n'], " ");
            out.push_str(&format!("- `{fen}` — {text}\n"));
        }
    }
    out
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn html_stats(name: &str, stats: &MoveStats) -> String {
    if stats.count == 0 {
        return format!("<div class=\"stat\"><h3>{name}</h3><p>No moves</p></div>");
    }
    format!(
        "<div class=\"stat\"><h3>{name}</h3><p><strong>{:.1}%</strong> accuracy</p><p>ACPL {:.1} cp</p><p>{} inaccuracies · {} mistakes · {} blunders</p><p class=\"dim\">{name} moves: {}</p></div>",
        stats.accuracy, stats.acpl, stats.inaccuracies, stats.mistakes, stats.blunders, stats.count
    )
}

/// Render a standalone HTML analysis report.
pub fn render_html(input: &ReportInput<'_>) -> String {
    let title = game_title(input.headers);
    let mut body = String::new();
    body.push_str(&format!(
        "<h1>Chess analysis report — {}</h1>",
        html_escape(&title)
    ));
    body.push_str(&format!(
        "<p class=\"dim\">Generated {}</p>",
        html_escape(input.generated)
    ));

    body.push_str("<section><h2>Game</h2>");
    if input.headers.is_empty() {
        body.push_str("<p><em>No PGN headers were supplied.</em></p>");
    } else {
        body.push_str("<table><thead><tr><th>Tag</th><th>Value</th></tr></thead><tbody>");
        for (key, value) in input.headers {
            body.push_str(&format!(
                "<tr><td>{}</td><td>{}</td></tr>",
                html_escape(key),
                html_escape(value)
            ));
        }
        body.push_str("</tbody></table>");
    }
    body.push_str(&format!(
        "<p><strong>Starting FEN:</strong> <code>{}</code></p><p><strong>Moves:</strong> {}</p>",
        html_escape(input.start_fen.trim()),
        input.sans.len()
    ));
    if input.sans.is_empty() {
        body.push_str("<p class=\"dim\">No moves recorded.</p>");
    } else {
        let labels: Vec<String> = input
            .sans
            .iter()
            .enumerate()
            .map(|(index, san)| {
                html_escape(&move_label(
                    input.start_fen,
                    index,
                    san,
                    input
                        .report
                        .and_then(|report| report.moves.get(index))
                        .and_then(|mv| mv.quality),
                ))
            })
            .collect();
        body.push_str(&format!("<p class=\"moveline\">{}</p>", labels.join(" ")));
    }
    body.push_str("</section>");

    if let (Some(graph), Some(report)) = (input.graph, input.report) {
        body.push_str("<section><h2>Evaluation summary</h2>");
        body.push_str(&format!(
            "<div class=\"stats\">{}{}</div>",
            html_stats("White", &report.white),
            html_stats("Black", &report.black)
        ));
        body.push_str(&format!(
            "<p class=\"dim\">Evaluated to depth {} · {} of {} positions scored.</p>",
            graph.depth,
            graph.scores.iter().filter(|s| s.is_some()).count(),
            graph.scores.len()
        ));
        body.push_str("<h3>Evaluation graph</h3>");
        body.push_str(&svg_graph(graph, Some(report), 760.0, 220.0));
        body.push_str("</section>");

        body.push_str("<section><h2>Key moments</h2>");
        if report.key_moments.is_empty() {
            body.push_str("<p>No large swings were detected.</p>");
        } else {
            body.push_str("<ol class=\"moments\">");
            for &index in &report.key_moments {
                let mv = &report.moves[index];
                let quality = mv.quality.unwrap();
                let side = if mv.side_white { "White" } else { "Black" };
                let label = move_label(input.start_fen, mv.index, &mv.san, mv.quality);
                let mut text = format!(
                    "{} ({side}) — {}: lost {:.1}% win probability / {:.0} cp",
                    label,
                    quality.label(),
                    mv.win_loss,
                    mv.loss_cp
                );
                if let Some(best) = mv.better_move() {
                    text.push_str(&format!("; best was {best}"));
                }
                body.push_str(&format!(
                    "<li><span class=\"badge\" style=\"background:{}\">{}</span> {}.</li>",
                    quality.color(),
                    html_escape(&text),
                    ""
                ));
            }
            body.push_str("</ol>");
        }
        body.push_str("</section>");

        body.push_str("<section><h2>Mistake summary</h2>");
        let mistakes = report.mistakes();
        if mistakes.is_empty() {
            body.push_str("<p>No inaccuracies, mistakes or blunders were flagged.</p>");
        } else {
            body.push_str("<table><thead><tr><th>Move</th><th>Side</th><th>Verdict</th><th>Win loss</th><th>Cp loss</th><th>Best move</th></tr></thead><tbody>");
            for mv in mistakes {
                let quality = mv.quality.unwrap();
                body.push_str(&format!(
                    "<tr><td>{}</td><td>{}</td><td style=\"color:{}\">{}</td><td>{:.1}%</td><td>{:.0}</td><td>{}</td></tr>",
                    html_escape(&move_label(input.start_fen, mv.index, &mv.san, mv.quality)),
                    if mv.side_white { "White" } else { "Black" },
                    quality.color(),
                    quality.label(),
                    mv.win_loss,
                    mv.loss_cp,
                    html_escape(mv.better_move().unwrap_or("—"))
                ));
            }
            body.push_str("</tbody></table>");
        }
        body.push_str("</section>");
    } else {
        body.push_str("<section><h2>Evaluation summary</h2><p><em>No game evaluation graph was available.</em></p></section>");
    }

    body.push_str("<section><h2>Engine lines</h2>");
    if input.engine_lines.is_empty() {
        body.push_str("<p class=\"dim\">No engine lines were recorded.</p>");
    } else {
        body.push_str("<pre>");
        for line in input.engine_lines {
            body.push_str(&html_escape(line));
            body.push('\n');
        }
        body.push_str("</pre>");
    }
    body.push_str("</section>");

    body.push_str("<section><h2>Saved notes</h2>");
    if input.notes.is_empty() {
        body.push_str("<p class=\"dim\">No saved notes for positions in this report.</p>");
    } else {
        body.push_str("<ul class=\"notes\">");
        for (fen, note) in input.notes {
            body.push_str(&format!(
                "<li><code>{}</code> — {}</li>",
                html_escape(fen),
                html_escape(note.trim())
            ));
        }
        body.push_str("</ul>");
    }
    body.push_str("</section>");

    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Chess analysis report — {title_esc}</title>\n<style>\n\
body {{ font-family: system-ui, -apple-system, Segoe UI, sans-serif; background:#1b1b20; color:#e8e8ee; margin:0; padding:32px; line-height:1.5; }}\n\
main {{ max-width: 860px; margin: 0 auto; }}\n\
h1 {{ font-size: 1.7rem; margin-top: 0; }}\n\
h2 {{ border-bottom: 1px solid #3a3a48; padding-bottom: 4px; margin-top: 2rem; }}\n\
h3 {{ margin-bottom: 0.4rem; }}\n\
code, pre {{ font-family: ui-monospace, Consolas, monospace; background:#1f1f26; }}\n\
code {{ padding: 1px 4px; border-radius: 3px; }}\n\
pre {{ padding: 12px; border-radius: 6px; overflow-x: auto; white-space: pre-wrap; }}\n\
table {{ border-collapse: collapse; width: 100%; margin: 12px 0; }}\n\
th, td {{ text-align: left; padding: 6px 10px; border-bottom: 1px solid #33333f; vertical-align: top; }}\n\
th {{ color: #9b9baa; font-weight: 600; }}\n\
.dim {{ color: #9b9baa; }}\n\
.stats {{ display: flex; gap: 16px; flex-wrap: wrap; }}\n\
.stat {{ flex: 1 1 240px; background: #1f1f26; border: 1px solid #33333f; border-radius: 8px; padding: 12px 16px; }}\n\
.stat p {{ margin: 4px 0; }}\n\
.badge {{ color: #fff; padding: 1px 6px; border-radius: 4px; font-size: 0.85em; }}\n\
svg {{ max-width: 100%; height: auto; }}\n\
</style>\n</head>\n<body>\n<main>\n{body}\n</main>\n</body>\n</html>\n",
        title_esc = html_escape(&title)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph_from_white_scores(white_scores: &[Option<i32>], white_to_move: &[bool]) -> GraphData {
        // Build side-to-move scores from desired White-POV centipawn values.
        let mut data = GraphData::with_depth(white_to_move.to_vec(), 14);
        for (ply, maybe) in white_scores.iter().enumerate() {
            if let Some(cp) = maybe {
                let stm = if white_to_move[ply] { *cp } else { -*cp };
                data.scores[ply] = Some(Score::Cp(stm));
            }
        }
        data
    }

    #[test]
    fn classifies_win_percentage_losses() {
        assert_eq!(MoveQuality::from_win_loss(0.0), None);
        assert_eq!(MoveQuality::from_win_loss(9.99), None);
        assert_eq!(
            MoveQuality::from_win_loss(10.0),
            Some(MoveQuality::Inaccuracy)
        );
        assert_eq!(
            MoveQuality::from_win_loss(19.99),
            Some(MoveQuality::Inaccuracy)
        );
        assert_eq!(MoveQuality::from_win_loss(20.0), Some(MoveQuality::Mistake));
        assert_eq!(
            MoveQuality::from_win_loss(29.99),
            Some(MoveQuality::Mistake)
        );
        assert_eq!(MoveQuality::from_win_loss(30.0), Some(MoveQuality::Blunder));
        assert_eq!(MoveQuality::Blunder.symbol(), "??");
        assert_eq!(MoveQuality::Mistake.symbol(), "?");
        assert_eq!(MoveQuality::Inaccuracy.symbol(), "?!");
        assert!((move_accuracy(0.0) - 100.0).abs() < 1e-3);
        assert!(move_accuracy(50.0) < move_accuracy(10.0));
        assert!((win_percent(0.0) - 50.0).abs() < 1e-9);
        assert!(win_percent(300.0) > 70.0);
    }

    #[test]
    fn builds_report_with_blunders_mistakes_and_best_moves() {
        // Moves: White, Black, White.
        let graph = graph_from_white_scores(
            &[Some(0), Some(100), Some(700), Some(0)],
            &[true, false, true, false],
        );
        let mut data = graph;
        data.best_moves[0] = Some("e4".to_owned());
        data.best_moves[1] = Some("Nf6".to_owned());
        data.best_moves[2] = Some("Nf3".to_owned());
        let sans = vec!["e4".to_owned(), "Qh5".to_owned(), "Ke2".to_owned()];
        let report = GameReport::build(&sans, &data);
        assert_eq!(report.moves.len(), 3);

        // 1. e4 was best (no loss).
        assert_eq!(report.moves[0].quality, None);
        assert_eq!(report.moves[0].better_move(), None);
        // 1... Qh5?? lost ~34% (700 cp swing) and Nf6 was best.
        assert_eq!(report.moves[1].quality, Some(MoveQuality::Blunder));
        assert!(!report.moves[1].side_white);
        assert_eq!(report.moves[1].loss_cp, 600.0);
        assert_eq!(report.moves[1].better_move(), Some("Nf6"));
        // 2. Ke2?? threw away 700 cp.
        assert_eq!(report.moves[2].quality, Some(MoveQuality::Blunder));
        assert_eq!(report.moves[2].loss_cp, 700.0);
        assert_eq!(report.moves[2].better_move(), Some("Nf3"));

        assert_eq!(report.white.count, 2);
        assert_eq!(report.white.blunders, 1);
        assert_eq!(report.black.count, 1);
        assert_eq!(report.black.blunders, 1);
        assert_eq!(report.white.acpl, 350.0);
        assert_eq!(report.black.acpl, 600.0);
        assert!(report.white.accuracy > 40.0 && report.white.accuracy < 70.0);
        assert_eq!(report.flagged_count(), 2);
        assert_eq!(report.key_moments, vec![2, 1]);
        assert_eq!(report.mistakes().len(), 2);
    }

    #[test]
    fn handles_missing_scores_and_inaccuracy_threshold() {
        let graph = graph_from_white_scores(
            &[Some(0), None, Some(0), Some(-120), Some(-130)],
            &[true, false, true, false, true],
        );
        let sans = vec![
            "e4".to_owned(),
            "e5".to_owned(),
            "Nf3".to_owned(),
            "Nc6".to_owned(),
        ];
        let report = GameReport::build(&sans, &graph);
        // Move 0 / move 1 lack a complete before/after pair, so they are unclassified.
        assert_eq!(report.moves[0].quality, None);
        assert!(report.moves[0].win_before.is_none());
        assert_eq!(report.moves[1].quality, None);
        // Move 2 is White going from 0 cp to -120 cp for White: an inaccuracy.
        assert_eq!(report.moves[2].quality, Some(MoveQuality::Inaccuracy));
        // Move 3 is Black; White's evaluation slips slightly further, so Black
        // did not lose anything.
        assert_eq!(report.moves[3].quality, None);
        assert_eq!(report.key_moments, vec![2]);

        // A real inaccuracy: White's expected score drops from 50% to ~38.5%
        // when the evaluation goes from 0 to -130 for White.
        let data = graph_from_white_scores(&[Some(0), Some(-130)], &[true, false]);
        let report = GameReport::build(&["e4".to_owned()], &data);
        assert_eq!(report.moves[0].quality, Some(MoveQuality::Inaccuracy));
        assert!(report.white.inaccuracies == 1);
    }

    #[test]
    fn move_numbering_honours_start_position() {
        assert_eq!(move_numbering(crate::position::START_FEN, 0), (1, true));
        assert_eq!(move_numbering(crate::position::START_FEN, 1), (1, false));
        assert_eq!(move_numbering(crate::position::START_FEN, 4), (3, true));
        let black_start = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(move_numbering(black_start, 0), (1, false));
        assert_eq!(move_numbering(black_start, 1), (2, true));
        assert_eq!(
            move_label(
                crate::position::START_FEN,
                4,
                "Nf3",
                Some(MoveQuality::Blunder)
            ),
            "3. Nf3??"
        );
        assert_eq!(
            move_label(black_start, 0, "e5", Some(MoveQuality::Mistake)),
            "1... e5?"
        );
    }

    #[test]
    fn markdown_and_html_reports_include_all_sections() {
        let mut graph =
            graph_from_white_scores(&[Some(0), Some(0), Some(700)], &[true, false, true]);
        graph.best_moves[0] = Some("e4".to_owned());
        graph.best_moves[1] = Some("Nf6".to_owned());
        let sans = vec!["e4".to_owned(), "Qh5".to_owned()];
        let report = GameReport::build(&sans, &graph);
        let headers = vec![
            ("Event".to_owned(), "Study <Open> & Co".to_owned()),
            ("White".to_owned(), "Alice".to_owned()),
            ("Black".to_owned(), "Bob".to_owned()),
            ("Result".to_owned(), "1-0".to_owned()),
        ];
        let notes = vec![(
            crate::position::START_FEN.to_owned(),
            "remember <the> centre & space".to_owned(),
        )];
        let lines = vec!["+0.31  e4 e5 Nf3".to_owned()];
        let input = ReportInput {
            headers: &headers,
            start_fen: crate::position::START_FEN,
            sans: &sans,
            graph: Some(&graph),
            report: Some(&report),
            notes: &notes,
            engine_lines: &lines,
            generated: "2026-12-16 12:00 UTC",
        };

        let md = render_markdown(&input);
        assert!(md.contains("# Chess analysis report — Alice - Bob"));
        assert!(md.contains("| Event | Study <Open> & Co |"));
        assert!(md.contains("<svg"));
        assert!(md.contains("polyline"));
        assert!(md.contains("Key moments"));
        assert!(md.contains("best was"));
        assert!(md.contains("Mistake summary"));
        assert!(md.contains("+0.31  e4 e5 Nf3"));
        assert!(md.contains("remember <the> centre & space"));
        assert!(md.contains("1. e4"));
        assert!(md.contains("1... Qh5??"));

        let html = render_html(&input);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("Study &lt;Open&gt; &amp; Co"));
        assert!(html.contains("remember &lt;the&gt; centre &amp; space"));
        assert!(html.contains("<svg"));
        assert!(html.contains("polyline"));
        assert!(html.contains("Key moments"));
        assert!(html.contains("Mistake summary"));
        assert!(html.contains("+0.31  e4 e5 Nf3"));
        assert!(html.contains("</html>"));
    }

    #[test]
    fn report_without_graph_still_renders() {
        let input = ReportInput {
            headers: &[],
            start_fen: crate::position::START_FEN,
            sans: &[],
            graph: None,
            report: None,
            notes: &[],
            engine_lines: &[],
            generated: "now",
        };
        let md = render_markdown(&input);
        assert!(md.contains("No game evaluation graph was available"));
        assert!(md.contains("No saved notes"));
        let html = render_html(&input);
        assert!(html.contains("No game evaluation graph was available"));
        assert!(html.contains("No engine lines were recorded"));
    }
}
