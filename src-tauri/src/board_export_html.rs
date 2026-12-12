use super::{relation_label, Content, Excerpt, ExportSnapshot, Source};
use std::{collections::BTreeMap, fmt::Write};

impl ExportSnapshot {
    pub(super) fn reading_html(&self) -> String {
        let title = text(&self.board.title);
        let version = self.board.version;
        let css = include_str!("board_export_reading.css");
        let mut html = format!(
            "<!doctype html>\n<html lang=\"zh-CN\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
             <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src 'self' file:; base-uri 'none'; form-action 'none'\">\
             <title>{title}</title><style>{css}</style></head><body><main>\
             <header class=\"work-header\"><h1>{title}</h1><p class=\"muted\">研究板版本 {version}"
        );
        if self.manifest.selected_node_ids.is_some() {
            html.push_str(" · 选定卡片");
        }
        html.push_str("</p>");
        if let Some(publication) = &self.manifest.publication {
            if let Some(author) = &publication.author {
                let _ = write!(html, "<p>署名 · {}</p>", text(author));
            }
            if let Some(license) = &publication.license {
                let _ = write!(
                    html,
                    "<dl class=\"license\"><dt>许可说明</dt><dd class=\"lines\">{}</dd></dl>",
                    text(license)
                );
            }
        }
        html.push_str("<nav aria-label=\"阅读导航\"><a href=\"README.md\">Markdown 版</a><a href=\"sources.json\">来源清单</a>");
        if !self.manifest.sources.is_empty() {
            html.push_str("<a href=\"#references\">跳到引用</a>");
        }
        html.push_str("</nav></header>");

        let cards: BTreeMap<_, _> = self.board.nodes.keys().zip(1..).collect();
        let sources: BTreeMap<_, _> = self.manifest.sources.keys().zip(1..).collect();
        let mut source_cards: BTreeMap<_, Vec<usize>> = BTreeMap::new();

        html.push_str("<section aria-labelledby=\"cards\"><h2 id=\"cards\">卡片</h2>");
        if self.board.nodes.is_empty() {
            html.push_str("<p>研究板暂无卡片。</p>");
        }
        for (id, node) in &self.board.nodes {
            let number = cards[id];
            let heading = match &node.content {
                Content::Group { title } => format!("分组 · {}", text(title)),
                Content::Text { .. } => "文字卡片".into(),
                Content::Reference { .. } => "引用卡片".into(),
            };
            let _ = write!(
                html,
                "<article id=\"card-{number}\" tabindex=\"-1\"><h3>{number}. {heading}</h3>"
            );
            if let Some(parent) = &node.parent_id {
                let parent = cards[parent];
                let _ = write!(html, "<p class=\"muted\">所属分组 · <a href=\"#card-{parent}\">卡片 {parent}</a></p>");
            }
            match &node.content {
                Content::Group { .. } => {}
                Content::Text { text: body } => {
                    let _ = write!(html, "<p class=\"lines\">{}</p>", text(body));
                }
                Content::Reference { reference_id } => {
                    source_cards.entry(reference_id).or_default().push(number);
                    let source = sources[reference_id];
                    let _ = write!(
                        html,
                        "<p><a href=\"#source-{source}\">查看引用 {source}</a></p>"
                    );
                }
            }
            html.push_str("</article>");
        }
        html.push_str("</section>");

        if !self.board.edges.is_empty() {
            html.push_str(
                "<section aria-labelledby=\"relations\"><h2 id=\"relations\">关系连线</h2><ul>",
            );
            for edge in self.board.edges.values() {
                let from = cards[&edge.source];
                let to = cards[&edge.target];
                let relation = relation_label(&edge.relation);
                let _ = write!(html, "<li><a href=\"#card-{from}\">卡片 {from}</a> → <a href=\"#card-{to}\">卡片 {to}</a> · {relation}");
                if !edge.label.trim().is_empty() {
                    let _ = write!(html, " · {}", text(&edge.label));
                }
                html.push_str("</li>");
            }
            html.push_str("</ul></section>");
        }

        if !sources.is_empty() {
            html.push_str(
                "<section aria-labelledby=\"references\"><h2 id=\"references\">引用与出处</h2>",
            );
            for (id, number) in sources {
                let _ = write!(
                    html,
                    "<article id=\"source-{number}\" tabindex=\"-1\"><h3>引用 {number}</h3>"
                );
                self.write_html_source(&mut html, id);
                html.push_str("<p class=\"backlinks\">返回卡片");
                for card in &source_cards[id] {
                    let _ = write!(html, " <a href=\"#card-{card}\">卡片 {card}</a>");
                }
                html.push_str("</p></article>");
            }
            html.push_str("</section>");
        }
        html.push_str("</main></body></html>\n");
        html
    }

    fn write_html_source(&self, html: &mut String, id: &str) {
        let Source::Saved {
            availability,
            source_name,
            note,
            excerpt,
            ..
        } = &self.manifest.sources[id]
        else {
            html.push_str("<p>引用已移除或缺失。</p>");
            return;
        };
        let source = text(source_name.as_deref().unwrap_or("未找到原件"));
        let status = availability.label();
        let _ = write!(html, "<p>{source} · {status}</p>");
        match excerpt {
            Excerpt::Text { quote, .. } => {
                let _ = write!(
                    html,
                    "<blockquote class=\"lines\">{}</blockquote>",
                    text(quote)
                );
            }
            Excerpt::Image { rect } => {
                let _ = write!(html, "<p class=\"muted\">保存区域 · 左 {:.2}% · 上 {:.2}% · 宽 {:.2}% · 高 {:.2}%</p>",
                    rect.x * 100., rect.y * 100., rect.width * 100., rect.height * 100.);
                if let Some(asset) = self.manifest.images.get(id) {
                    let _ = write!(
                        html,
                        "<img src=\"{}\" alt=\"引用原图 · {source}\">",
                        asset.path
                    );
                }
            }
        }
        if !note.trim().is_empty() {
            let _ = write!(html, "<p class=\"lines\">{}</p>", text(note));
        }
    }
}

fn text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}
