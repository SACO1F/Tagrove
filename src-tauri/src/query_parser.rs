//! Bounded offline rules with original UTF-16 spans. No model, SQL or timezone inference.
use crate::{model::*, query_plan::*};
use serde::Deserialize;
use serde_json::{json, Value};

fn separator(c: char) -> bool {
    matches!(
        c,
        ',' | '，' | '。' | ';' | '；' | '!' | '！' | '?' | '？' | '\n' | '\r'
    )
}
struct Scan {
    chars: Vec<char>,
    masked: Vec<bool>,
    spans: Vec<InterpretedSpan>,
    unresolved: Vec<Unresolved>,
}
impl Scan {
    fn new(raw: &str) -> Self {
        let chars: Vec<_> = raw.chars().collect();
        Self {
            masked: vec![false; chars.len()],
            chars,
            spans: vec![],
            unresolved: vec![],
        }
    }
    fn text(&self, a: usize, b: usize) -> String {
        self.chars[a..b].iter().collect()
    }
    fn word(&self, i: usize, word: &str) -> Option<usize> {
        let chars: Vec<_> = word.chars().collect();
        let end = i + chars.len();
        (end <= self.chars.len()
            && self.chars[i..end]
                .iter()
                .zip(&chars)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
            && !self.masked[i..end].iter().any(|v| *v))
        .then_some(end)
    }
    fn utf16(&self, i: usize) -> usize {
        crate::anchors::scalar_to_utf16(&self.chars.iter().collect::<String>(), i)
            .expect("scanner indices are validated character boundaries")
    }
    fn consume(&mut self, a: usize, b: usize, rule: &str) {
        self.spans.push(InterpretedSpan {
            start: self.utf16(a),
            end: self.utf16(b),
            rule: rule.into(),
        });
        self.masked[a..b].fill(true);
    }
    fn reject(&mut self, a: usize, b: usize, reason: &str) {
        let text = self.text(a, b).trim().to_string();
        if !self
            .unresolved
            .iter()
            .any(|r| r.text == text && r.reason == reason)
        {
            self.unresolved.push(Unresolved {
                text,
                reason: reason.into(),
            });
        }
        self.masked[a..b].fill(true);
    }
    fn clause_end(&self, i: usize) -> usize {
        (i..self.chars.len())
            .find(|j| separator(self.chars[*j]))
            .unwrap_or(self.chars.len())
    }
    fn clause_start(&self, i: usize) -> usize {
        (0..i)
            .rfind(|j| separator(self.chars[*j]))
            .map_or(0, |j| j + 1)
    }
    fn left(&self, i: usize) -> bool {
        i == 0
            || self.masked[i - 1]
            || self.chars[i - 1].is_whitespace()
            || separator(self.chars[i - 1])
            || matches!(self.chars[i - 1], '的' | '和' | '与' | '或')
    }
    fn right(&self, i: usize) -> bool {
        i == self.chars.len()
            || self.masked[i]
            || self.chars[i].is_whitespace()
            || separator(self.chars[i])
            || matches!(self.chars[i], '的' | '和' | '与' | '或')
    }
    fn remainder(&self) -> String {
        let mut pieces = vec![];
        let mut i = 0;
        while i < self.chars.len() {
            if self.masked[i] || separator(self.chars[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < self.chars.len() && !self.masked[i] && !separator(self.chars[i]) {
                i += 1;
            }
            let raw = self.text(start, i);
            let mut text = raw.trim();
            if start > 0
                && self.masked[start - 1]
                && text.starts_with('的')
                && !text.starts_with("的确")
            {
                text = text.strip_prefix('的').unwrap().trim();
            }
            if ["的", "和", "与", "或", "以及", "并且", "并"].contains(&text) {
                continue;
            }
            for prefix in ["寻找与", "查找与", "搜索与", "寻找", "查找", "搜索", "关于"]
            {
                if let Some(rest) = text.strip_prefix(prefix) {
                    text = rest.trim();
                    break;
                }
            }
            for suffix in ["有关的内容", "相关的内容", "有关的资料", "相关的资料"]
            {
                if let Some(rest) = text.strip_suffix(suffix) {
                    text = rest.trim();
                    break;
                }
            }
            if !text.is_empty() {
                pieces.push(text.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        pieces.join(" ")
    }
}

pub fn parse(raw: &str, tags: &[Tag], anchor: i64) -> Result<QueryPlan> {
    parse_impl(raw, tags, anchor, None, None)
}
pub fn parse_with_timezone(
    raw: &str,
    tags: &[Tag],
    anchor: i64,
    zone: &str,
    basis: Option<DateBasis>,
) -> Result<QueryPlan> {
    crate::query_dates::timezone(zone)?;
    parse_impl(raw, tags, anchor, Some(zone), basis)
}
fn parse_impl(
    raw: &str,
    tags: &[Tag],
    anchor: i64,
    zone: Option<&str>,
    selected_basis: Option<DateBasis>,
) -> Result<QueryPlan> {
    if raw.trim().is_empty() || raw.encode_utf16().count() > 256 {
        return Err(err("FILTER_TEXT", "请输入 1～256 个 UTF-16 字符的查找描述"));
    }
    let mut scan = Scan::new(raw);
    let mut q = Query {
        scope: "all".into(),
        search_mode: "unified".into(),
        mode: "all".into(),
        sort: "relevance".into(),
        direction: "desc".into(),
        limit: 100,
        ..Default::default()
    };
    // Quotes have highest priority: type/date words inside tag names are never rules.
    let mut i = 0;
    let mut last_tag: Option<(usize, bool)> = None;
    while i < scan.chars.len() {
        let close = match scan.chars[i] {
            '「' => '」',
            '“' => '”',
            '"' => '"',
            _ => {
                i += 1;
                continue;
            }
        };
        let mut begin = i;
        let mut exclude = false;
        let mut explicit = false;
        let prefix = scan.text(scan.clause_start(i), i);
        let trimmed = prefix.trim_end();
        for (word, negative) in [
            ("不包含", true),
            ("排除", true),
            ("不含", true),
            ("没有", true),
            ("包含", false),
            ("标签", false),
        ] {
            if trimmed.ends_with(word) {
                begin = scan.clause_start(i) + trimmed.chars().count() - word.chars().count();
                exclude = negative;
                explicit = true;
                break;
            }
        }
        let Some(end) = (i + 1..scan.chars.len()).find(|j| scan.chars[*j] == close) else {
            scan.reject(begin, scan.chars.len(), "unclosed_quote");
            break;
        };
        if let Some(negative) = ["不要排除", "不排除", "不用排除", "无需排除", "不必排除"]
            .iter()
            .find(|word| trimmed.ends_with(**word))
        {
            let start = scan.clause_start(i) + trimmed.chars().count() - negative.chars().count();
            scan.reject(start, end + 1, "negation_unsupported");
            i = end + 1;
            continue;
        }
        if !explicit {
            if let Some((previous_end, previous_exclude)) = last_tag {
                let gap = scan.text(previous_end, i);
                if ["", "和", "与", "、"].contains(&gap.trim()) {
                    exclude = previous_exclude;
                } else if ["或", "或者"].contains(&gap.trim()) {
                    scan.reject(previous_end, i, "tag_logic_unsupported");
                }
            }
        }
        let name = scan.text(i + 1, end);
        let matched: Vec<_> = tags
            .iter()
            .filter(|t| crate::tag_aliases::matches(t, &name))
            .collect();
        if matched.len() != 1 {
            scan.reject(
                begin,
                end + 1,
                if matched.is_empty() {
                    "unknown_tag"
                } else {
                    "ambiguous_tag"
                },
            );
        } else {
            let target = if exclude {
                &mut q.exclude
            } else {
                &mut q.include
            };
            if !target.contains(&matched[0].id) {
                target.push(matched[0].id.clone());
            }
            scan.consume(
                begin,
                end + 1,
                if exclude {
                    "tag.exclude"
                } else {
                    "tag.include"
                },
            );
        }
        last_tag = Some((end + 1, exclude));
        i = end + 1;
    }
    let mut basis = selected_basis.unwrap_or(DateBasis::Modified);
    let mut parsed_date = None;
    if zone.is_some()
        && (0..scan.chars.len()).any(|i| {
            [
                "最近",
                "看过",
                "浏览过",
                "查看时间",
                "查看过",
                "查看的",
                "今天",
                "昨天",
                "上个月",
                "本月",
                "去年",
                "今年",
                "上周",
                "本周",
            ]
            .iter()
            .any(|w| scan.word(i, w).is_some())
        })
    {
        let mut explicit_basis = None;
        for i in 0..scan.chars.len() {
            if scan.masked[i] {
                continue;
            }
            let found = [
                ("加入资料库的", DateBasis::Added),
                ("加入资料库", DateBasis::Added),
                ("加入时间", DateBasis::Added),
                ("添加时间", DateBasis::Added),
                ("加入的", DateBasis::Added),
                ("添加的", DateBasis::Added),
                ("查看时间", DateBasis::Viewed),
                ("查看过的", DateBasis::Viewed),
                ("查看过", DateBasis::Viewed),
                ("查看的", DateBasis::Viewed),
                ("看过的", DateBasis::Viewed),
                ("看过", DateBasis::Viewed),
                ("浏览过的", DateBasis::Viewed),
                ("浏览过", DateBasis::Viewed),
                ("修改时间", DateBasis::Modified),
                ("修改的", DateBasis::Modified),
            ]
            .iter()
            .find_map(|(w, b)| scan.word(i, w).map(|end| (end, *b)));
            if let Some((end, b)) = found {
                if b == DateBasis::Viewed
                    && ["没", "没有", "未", "未曾", "不曾", "从未", "不"]
                        .iter()
                        .any(|word| scan.text(i.saturating_sub(3), i).ends_with(*word))
                {
                    let start = scan.clause_start(i);
                    let stop = scan.clause_end(i);
                    scan.reject(start, stop, "negation_unsupported");
                    continue;
                }
                if explicit_basis.is_some_and(|prior| prior != b)
                    || selected_basis.is_some_and(|selected| selected != b)
                {
                    scan.reject(i, end, "date_basis_conflict");
                } else {
                    explicit_basis = Some(b);
                    basis = b;
                    scan.consume(
                        i,
                        end,
                        if b == DateBasis::Added {
                            "date.basis.added"
                        } else if b == DateBasis::Viewed {
                            "date.basis.viewed"
                        } else {
                            "date.basis.modified"
                        },
                    );
                }
            }
        }
    }
    // Unsupported clauses are masked before positive rules. Never turn a negated
    // type, viewing event or calendar date into a positive/modified constraint.
    for i in 0..scan.chars.len() {
        if scan.masked[i] {
            continue;
        }
        if [
            "看过",
            "打开过",
            "浏览过",
            "查看过",
            "查看的",
            "查看时间",
            "用于",
            "采用",
            "加入",
            "添加",
        ]
        .iter()
        .any(|w| scan.word(i, w).is_some())
        {
            let a = scan.clause_start(i);
            let b = scan.clause_end(i);
            scan.reject(a, b, "experience_or_added_unsupported");
        } else if zone.is_none()
            && ["今天", "昨天", "上个月", "本月", "去年", "今年", "上周"]
                .iter()
                .any(|w| scan.word(i, w).is_some())
        {
            let a = scan.clause_start(i);
            let b = scan.clause_end(i);
            scan.reject(a, b, "calendar_date_requires_timezone");
        } else if [
            "不想要",
            "不需要",
            "不要",
            "不是",
            "不含",
            "没有",
            "排除",
            "未收藏",
            "不收藏",
            "非图片",
            "非pdf",
            "非文本",
        ]
        .iter()
        .any(|w| scan.word(i, w).is_some())
        {
            let b = scan.clause_end(i);
            scan.reject(i, b, "negation_unsupported");
        }
    }
    let mut date_seen = false;
    for i in 0..scan.chars.len() {
        if scan.masked[i] || !scan.left(i) {
            continue;
        }
        if let Some(zone) = zone {
            if let Some((end, period)) = [
                "上个月",
                "今天",
                "昨天",
                "本月",
                "去年",
                "今年",
                "上周",
                "本周",
            ]
            .iter()
            .find_map(|w| scan.word(i, w).map(|end| (end, *w)))
            {
                if date_seen {
                    scan.reject(i, end, "date_conflict");
                    continue;
                }
                match crate::query_dates::range(period, anchor, zone, basis) {
                    Ok(date) => {
                        q.from = date.from;
                        q.to = date.to_exclusive;
                        parsed_date = Some(date);
                        date_seen = true;
                        scan.consume(i, end, "date.calendar");
                    }
                    Err(_) => scan.reject(i, end, "calendar_boundary_unavailable"),
                }
                continue;
            }
        }
        if date_seen {
            if let Some(end) = ["修改时间", "修改的", "修改"]
                .iter()
                .find_map(|w| scan.word(i, w).filter(|end| scan.right(*end)))
            {
                scan.consume(i, end, "date.basis.modified");
                continue;
            }
        }
        let fixed = [("最近一个月", 30), ("最近一周", 7)];
        let mut date = fixed
            .iter()
            .find_map(|(w, n)| scan.word(i, w).map(|end| (end, *n)));
        if date.is_none() {
            if let Some(a) = scan.word(i, "最近") {
                let mut b = a;
                while b < scan.chars.len() && scan.chars[b].is_ascii_digit() && !scan.masked[b] {
                    b += 1;
                }
                if b > a && scan.word(b, "天").is_some() {
                    let n = scan.text(a, b).parse::<i64>().unwrap_or(i64::MAX);
                    date = Some((b + 1, n));
                }
            }
        }
        if let Some((mut end, days)) = date {
            for _ in 0..3 {
                if let Some(next) = ["修改时间", "修改的", "修改", "内", "的"]
                    .iter()
                    .find_map(|w| scan.word(end, w))
                {
                    end = next;
                } else {
                    break;
                }
            }
            if !(1..=3650).contains(&days) {
                scan.reject(i, end, "date_range_unsupported");
                continue;
            }
            if date_seen {
                scan.reject(i, end, "date_conflict");
                continue;
            }
            q.from = anchor.checked_sub(days * 86_400_000);
            q.to = anchor.checked_add(1);
            if q.from.is_none() || q.to.is_none() {
                return Err(err("FILTER_TEXT", "时间范围超出可表示范围"));
            }
            date_seen = true;
            if let Some(zone) = zone {
                parsed_date = Some(DateConstraint {
                    basis,
                    from: q.from,
                    to_exclusive: q.to,
                    timezone: zone.into(),
                });
            }
            scan.consume(i, end, "date.modified.rolling");
        }
    }
    for i in 0..scan.chars.len() {
        if scan.masked[i] || !scan.left(i) {
            continue;
        }
        let scopes = [
            ("我的收藏", "starred"),
            ("收藏", "starred"),
            ("待整理", "inbox"),
            ("需要关注", "unavailable"),
            ("丢失", "unavailable"),
        ];
        if let Some((end, scope)) = scopes.iter().find_map(|(w, s)| {
            scan.word(i, w)
                .filter(|end| scan.right(*end))
                .map(|end| (end, *s))
        }) {
            if q.scope != "all" && q.scope != scope {
                scan.reject(i, end, "scope_conflict");
            } else {
                q.scope = scope.into();
                scan.consume(i, end, "scope");
            }
            continue;
        }
        for (word, kind) in [
            ("markdown", "text"),
            ("office", "office"),
            ("照片", "image"),
            ("图片", "image"),
            ("文本", "text"),
            ("html", "text"),
            ("docx", "office"),
            ("xlsx", "office"),
            ("excel", "office"),
            ("word", "office"),
            ("ppt", "office"),
            ("pdf", "pdf"),
        ] {
            if let Some(end) = scan.word(i, word).filter(|end| scan.right(*end)) {
                if !q.kinds.iter().any(|s| s == kind) {
                    q.kinds.push(kind.into());
                }
                scan.consume(i, end, "kind");
                break;
            }
        }
    }
    if q.include.iter().any(|id| q.exclude.contains(id)) {
        scan.unresolved.push(Unresolved {
            text: raw.into(),
            reason: "tag_conflict".into(),
        });
    }
    q.text = scan.remainder();
    if q.text.is_empty() && scan.spans.is_empty() && scan.unresolved.is_empty() {
        scan.unresolved.push(Unresolved {
            text: raw.into(),
            reason: "empty_query".into(),
        });
    }
    if basis == DateBasis::Viewed
        && parsed_date.is_none()
        && zone.is_some()
        && !scan.spans.is_empty()
    {
        parsed_date = Some(DateConstraint {
            basis,
            from: q.from,
            to_exclusive: q.to,
            timezone: zone.unwrap().into(),
        });
    }
    let mut plan = QueryPlan::from_legacy(&q);
    if zone.is_some() {
        plan.constraints.date = parsed_date;
    }
    plan.raw_text = raw.into();
    plan.interpretation = Interpretation::SpanRules;
    scan.spans.sort_by_key(|s| s.start);
    plan.interpreted_spans = scan.spans;
    plan.unresolved = scan.unresolved;
    Ok(plan)
}

impl crate::db::Store {
    pub fn parsed_query_preview(&self, v: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Request {
            text: String,
            anchor: Option<i64>,
            parser: Option<String>,
            timezone: Option<String>,
            date_basis: Option<DateBasis>,
            mode: Option<String>,
            base_query: Option<Query>,
        }
        if v.to_string().len() > 65_536 {
            return Err(err("INVALID_INPUT", "查询预览超出大小限制"));
        }
        let request: Request =
            serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if request
            .parser
            .as_deref()
            .is_some_and(|p| p != "spans" && p != "dates")
        {
            return Err(err("INVALID_INPUT", "未知查询解析方式"));
        }
        let anchor = request.anchor.unwrap_or_else(now);
        if (now() as i128 - anchor as i128).abs() > 300_000 {
            return Err(err("FILTER_EXPIRED", "筛选预览已过期，请重新解析"));
        }
        let tags = self.tag_pool()?;
        let dates = request.parser.as_deref() == Some("dates") || request.timezone.is_some();
        if (dates || request.date_basis.is_some()) && request.timezone.is_none() {
            return Err(err("INVALID_INPUT", "日期预览需要明确的 IANA 时区"));
        }
        let mode = request.mode.as_deref().unwrap_or("replace");
        if !["replace", "merge"].contains(&mode)
            || (mode == "merge" && request.base_query.is_none())
            || (mode == "replace" && request.base_query.is_some())
        {
            return Err(err(
                "INVALID_INPUT",
                "请明确选择替换或合并，并提供合并前的筛选",
            ));
        }
        let mut plan = if dates {
            parse_with_timezone(
                &request.text,
                &tags,
                anchor,
                request.timezone.as_deref().unwrap(),
                request.date_basis,
            )?
        } else {
            parse(&request.text, &tags, anchor)?
        };
        let base_rules = if let Some(base) = &request.base_query {
            plan = crate::query_merge::merge(plan, base, &tags);
            preview_rules(&QueryPlan::from_legacy(base), &tags, anchor, true)?
        } else {
            vec![]
        };
        let query = if plan.unresolved.is_empty() {
            Some(plan.to_legacy()?)
        } else {
            None
        };
        let rules = preview_rules(&plan, &tags, anchor, dates)?;
        Ok(
            json!({"fingerprint":query.as_ref().map(crate::retrieval::fingerprint),"plan":plan,"query":query,"rules":rules,"anchor":anchor,"viewHistory":if plan.constraints.date.as_ref().is_some_and(|d|d.basis==DateBasis::Viewed){Some(crate::memory_events::status(&self.conn)?)}else{None},"warnings":[],"mode":mode,"baseRules":base_rules}),
        )
    }
}
fn preview_rules(plan: &QueryPlan, tags: &[Tag], anchor: i64, dates: bool) -> Result<Vec<String>> {
    let mut rules = vec![];
    let c = &plan.constraints;
    if c.scope != "all" {
        rules.push(format!(
            "范围：{}",
            match c.scope.as_str() {
                "starred" => "我的收藏",
                "inbox" => "待整理",
                _ => "需要关注",
            }
        ));
    }
    for kind in &c.kinds {
        rules.push(format!(
            "类型：{}",
            match kind.as_str() {
                "pdf" => "PDF",
                "image" => "图片",
                "office" => "Office",
                _ => "文本 / HTML",
            }
        ));
    }
    for (ids, label) in [
        (&c.include_tag_ids, "包含标签"),
        (&c.exclude_tag_ids, "排除标签"),
    ] {
        for id in ids {
            let tag = tags
                .iter()
                .find(|t| t.id == *id)
                .map(|t| t.name.as_str())
                .unwrap_or("已失效标签");
            rules.push(format!("{label}：{tag}"));
        }
    }
    if dates {
        if let Some(date) = &c.date {
            rules.push(crate::query_dates::label(date)?);
        }
    } else if let Some(from) = c.date.as_ref().and_then(|d| d.from) {
        rules.push(format!(
            "修改时间：过去 {} 天（以本次解析时间为准）",
            (anchor - from) / 86_400_000
        ));
    }
    if !c.directory.is_empty() {
        rules.push(format!(
            "目录：{}{}",
            c.directory,
            if c.recursive {
                "（含子目录）"
            } else {
                ""
            }
        ));
    }
    if !c.status.is_empty() {
        rules.push(format!("文件状态：{}", c.status));
    }
    if !c.source_host.is_empty() {
        rules.push(format!("来源：{}", c.source_host));
    }
    if !c.capture_kind.is_empty() {
        rules.push(format!("采集类型：{}", c.capture_kind));
    }
    Ok(rules)
}

#[cfg(test)]
#[path = "query_parser_tests.rs"]
mod tests;
