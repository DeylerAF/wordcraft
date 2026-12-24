//! A whole look, told as what it changes in the look of a style.

use wordcraft_doc::props::{Borders, CharProps, Highlight, LineSpacing, NumRef, ParaProps, TabAlign, TabStop, VertAlign};
use wordcraft_doc::resolve::{ResolvedChar, ResolvedPara};

use super::look::NO_LINE;

/// Lengths are said in twentieths of a point.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

fn length(is: f32, was: f32) -> Option<f32> {
    (!same(is, was)).then_some(is)
}

fn change<T: PartialEq>(is: T, was: &T) -> Option<T> {
    (is != *was).then_some(is)
}

fn switch(is: Option<bool>, was: bool) -> Option<bool> {
    change(is.unwrap_or(false), &was)
}

/// The words `words` of letters over the look `base`; `plain` is that of `\plain`.
pub(super) fn chars(words: &CharProps, base: &ResolvedChar, plain: &ResolvedChar) -> CharProps {
    let font = words.font.clone().unwrap_or_else(|| plain.font.clone());
    let size = words.size.unwrap_or(plain.size);
    let (bold, italic) = (words.bold.unwrap_or(false), words.italic.unwrap_or(false));
    // Letters of a complex script have the look of the others, unless a style says their own.
    let of_font = if base.font_cs == base.font { &font } else { &base.font_cs };
    let of_size = if same(base.size_cs, base.size) { size } else { base.size_cs };
    let of_bold = if base.bold_cs == base.bold { bold } else { base.bold_cs };
    let of_italic = if base.italic_cs == base.italic { italic } else { base.italic_cs };
    let highlight = words.highlight.unwrap_or(Highlight::None);
    let border = words.border.filter(|line| line.is_visible());
    CharProps {
        font_cs: words.font_cs.clone().filter(|f| f != of_font),
        size_cs: words.size_cs.filter(|s| !same(*s, of_size)),
        bold_cs: words.bold_cs.filter(|b| *b != of_bold),
        italic_cs: words.italic_cs.filter(|i| *i != of_italic),
        font_ea: words.font_ea.clone().filter(|f| base.font_ea.as_ref() != Some(f)),
        lang_bidi: words.lang_bidi.clone(),
        lang_ea: words.lang_ea.clone(),
        font: change(font, &base.font),
        size: length(size, base.size),
        bold: change(bold, &base.bold),
        italic: change(italic, &base.italic),
        underline: change(words.underline.unwrap_or_default(), &base.underline),
        underline_color: words.underline_color.filter(|c| base.underline_color != Some(*c)),
        strike: switch(words.strike, base.strike),
        double_strike: switch(words.double_strike, base.double_strike),
        color: change(words.color.unwrap_or_default(), &base.color),
        highlight: (highlight.rgb() != base.highlight).then_some(highlight),
        shading: words.shading.filter(|c| base.shading != Some(*c)),
        border: (border != base.border).then(|| border.unwrap_or(NO_LINE)),
        vert_align: change(words.vert_align.unwrap_or(VertAlign::Baseline), &base.vert_align),
        caps: switch(words.caps, base.caps),
        small_caps: switch(words.small_caps, base.small_caps),
        hidden: switch(words.hidden, base.hidden),
        web_hidden: words.web_hidden,
        snap_to_grid: words.snap_to_grid,
        spacing: length(words.spacing.unwrap_or(0.0), base.spacing),
        scale: length(words.scale.unwrap_or(100.0), base.scale),
        position: length(words.position.unwrap_or(0.0), base.position),
        kern: length(words.kern.unwrap_or(0.0), base.kern),
        emphasis: change(words.emphasis.unwrap_or_default(), &base.emphasis),
        outline: switch(words.outline, base.outline),
        shadow: switch(words.shadow, base.shadow),
        emboss: switch(words.emboss, base.emboss),
        engrave: switch(words.engrave, base.engrave),
        lang: words.lang.clone().or_else(|| plain.lang.clone()).filter(|l| base.lang.as_ref() != Some(l)),
        no_proof: switch(words.no_proof, base.no_proof),
        rtl: switch(words.rtl, base.rtl),
        link: words.link.clone(),
        ins: words.ins,
        del: words.del,
        ..CharProps::default()
    }
}

/// Takes out of `$out` what `$words` does not say.
macro_rules! only_said {
    ($out:ident, $words:ident, $($field:ident)*) => { $(if $words.$field.is_none() { $out.$field = None; })* };
}

/// The same for a file whose words are only what changes: what they do not say is as in the style.
pub(super) fn said_chars(words: &CharProps, base: &ResolvedChar, plain: &ResolvedChar) -> CharProps {
    let mut out = chars(words, base, plain);
    only_said!(out, words, font size bold italic underline strike double_strike color highlight border vert_align caps small_caps hidden);
    only_said!(out, words, spacing scale position kern emphasis outline shadow emboss engrave lang no_proof rtl);
    out
}

/// The same for the words of a paragraph.
pub(super) fn said_para(words: &ParaProps, base: &ResolvedPara, numbering: Option<NumRef>, indents: Indents) -> ParaProps {
    let mut out = para(words, base, numbering, indents);
    only_said!(out, words, align indent_left indent_right indent_first space_before space_after space_before_auto space_after_auto line_spacing);
    only_said!(out, words, contextual_spacing mirror_indents keep_next keep_lines page_break_before widow_control tabs borders);
    only_said!(out, words, suppress_hyphens suppress_line_numbers bidi);
    out
}

/// Where the text of a paragraph begins when it does not say it: its left and its first line's.
pub(super) type Indents = (f32, f32);

/// The words `words` of a paragraph over the look `base`, whose list is `numbering` and would
/// begin at `indents`.
pub(super) fn para(words: &ParaProps, base: &ResolvedPara, numbering: Option<NumRef>, indents: Indents) -> ParaProps {
    let (before, after) = (words.space_before_auto == Some(true), words.space_after_auto == Some(true));
    let space = |auto: bool, was_auto: bool, is: Option<f32>, was: f32| {
        let is = is.unwrap_or(0.0);
        if auto {
            None
        } else if was_auto {
            Some(is)
        } else {
            length(is, was)
        }
    };
    ParaProps {
        align: change(words.align.unwrap_or_default(), &base.align),
        indent_left: length(words.indent_left.unwrap_or(0.0), indents.0),
        indent_right: length(words.indent_right.unwrap_or(0.0), base.indent_right),
        indent_first: length(words.indent_first.unwrap_or(0.0), indents.1),
        space_before: space(before, base.before_auto, words.space_before, base.space_before),
        space_after: space(after, base.after_auto, words.space_after, base.space_after),
        space_before_auto: change(before, &base.before_auto),
        space_after_auto: change(after, &base.after_auto),
        line_spacing: line_spacing(words.line_spacing.unwrap_or(LineSpacing::Multiple(1.0)), base.line_spacing),
        contextual_spacing: switch(words.contextual_spacing, base.contextual_spacing),
        mirror_indents: switch(words.mirror_indents, base.mirror_indents),
        adjust_right_indent: words.adjust_right_indent.filter(|is| *is != base.adjust_right_indent),
        keep_next: switch(words.keep_next, base.keep_next),
        keep_lines: switch(words.keep_lines, base.keep_lines),
        page_break_before: switch(words.page_break_before, base.page_break_before),
        // these two are of the style when the paragraph does not say them
        widow_control: words.widow_control.filter(|is| *is != base.widow_control),
        outline_level: words.outline_level.filter(|level| base.outline_level.unwrap_or(9) != *level),
        numbering,
        tabs: tabs(words.tabs.as_deref().unwrap_or_default(), &base.tabs),
        shading: words.shading.filter(|c| base.shading != Some(*c)),
        borders: borders(words.borders, base.borders),
        suppress_hyphens: switch(words.suppress_hyphens, base.suppress_hyphens),
        suppress_line_numbers: switch(words.suppress_line_numbers, base.suppress_line_numbers),
        bidi: words.bidi.filter(|is| *is != base.bidi),
        drop_cap: words.drop_cap,
        drop_cap_margin: words.drop_cap_margin,
        frame: words.frame.clone().filter(|frame| base.frame.as_ref() != Some(frame)),
        kinsoku: words.kinsoku.filter(|is| *is != base.kinsoku),
        word_wrap: words.word_wrap.filter(|is| *is != base.word_wrap),
        overflow_punct: words.overflow_punct.filter(|is| *is != base.overflow_punct),
        top_line_punct: words.top_line_punct.filter(|is| *is != base.top_line_punct),
        auto_space_de: words.auto_space_de.filter(|is| *is != base.auto_space_de),
        auto_space_dn: words.auto_space_dn.filter(|is| *is != base.auto_space_dn),
        snap_to_grid: words.snap_to_grid.filter(|is| *is != base.snap_to_grid),
        text_alignment: words.text_alignment,
        ..ParaProps::default()
    }
}

fn line_spacing(is: LineSpacing, was: LineSpacing) -> Option<LineSpacing> {
    let same = match (is, was) {
        // they are told in two hundred and fortieths of a line
        (LineSpacing::Multiple(a), LineSpacing::Multiple(b)) => (a - b).abs() < 0.003,
        (LineSpacing::AtLeast(a), LineSpacing::AtLeast(b)) | (LineSpacing::Exactly(a), LineSpacing::Exactly(b)) => same(a, b),
        _ => false,
    };
    (!same).then_some(is)
}

/// The tab stops that are not in the style, and the ones of the style that are not here.
fn tabs(is: &[TabStop], was: &[TabStop]) -> Option<Vec<TabStop>> {
    let has = |all: &[TabStop], one: &TabStop| all.iter().any(|stop| same(stop.pos, one.pos) && stop.align == one.align && stop.leader == one.leader);
    let gone = was.iter().filter(|stop| !is.iter().any(|new| same(new.pos, stop.pos)));
    let gone = gone.map(|stop| TabStop { align: TabAlign::Clear, ..*stop });
    let mut stops: Vec<TabStop> = is.iter().filter(|stop| !has(was, stop)).cloned().chain(gone).collect();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    (!stops.is_empty()).then_some(stops)
}

/// The lines around a paragraph, of which a side without one says so where the style has it.
fn borders(is: Option<Borders>, was: Option<Borders>) -> Option<Borders> {
    let shown = |b: Option<Borders>| {
        let b = b.unwrap_or_default();
        [b.top, b.left, b.bottom, b.right, b.between].map(|line| line.filter(|line| line.is_visible()))
    };
    let (is, was) = (shown(is), shown(was));
    if is == was {
        return None;
    }
    let mut sides = is.into_iter().zip(was).map(|(is, was)| is.or(was.map(|_| NO_LINE)));
    let mut next = || sides.next().flatten();
    Some(Borders { top: next(), left: next(), bottom: next(), right: next(), between: next(), inside_v: None })
}
