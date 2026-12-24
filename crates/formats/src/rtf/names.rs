//! The words and numbers of RTF for what the document names: languages, styles, lines, tab
//! stops, underlines, kinds of number and shapes. The reader and the writer share them.

use wordcraft_doc::para::ShapeKind;
use wordcraft_doc::props::{BorderStyle, EmphasisMark, Underline};
use wordcraft_doc::section::NumFormat;

/// A language's tag and the number Windows gives it (`\langN`). Of several with one tag or number
/// the first is the one meant.
const LANGUAGES: [(&str, u32); 205] = [
    ("en-US", 0x0409),
    ("en", 0x0409),
    ("en-GB", 0x0809),
    ("en-AU", 0x0C09),
    ("en-CA", 0x1009),
    ("en-NZ", 0x1409),
    ("en-IE", 0x1809),
    ("en-ZA", 0x1C09),
    ("en-IN", 0x4009),
    ("es-ES", 0x0C0A),
    ("es", 0x0C0A),
    ("es-ES", 0x040A),
    ("es-MX", 0x080A),
    ("es-GT", 0x100A),
    ("es-CR", 0x140A),
    ("es-PA", 0x180A),
    ("es-DO", 0x1C0A),
    ("es-VE", 0x200A),
    ("es-CO", 0x240A),
    ("es-PE", 0x280A),
    ("es-AR", 0x2C0A),
    ("es-EC", 0x300A),
    ("es-CL", 0x340A),
    ("es-UY", 0x380A),
    ("es-PY", 0x3C0A),
    ("es-BO", 0x400A),
    ("es-SV", 0x440A),
    ("es-HN", 0x480A),
    ("es-NI", 0x4C0A),
    ("es-PR", 0x500A),
    ("es-US", 0x540A),
    ("es-419", 0x580A),
    ("ar-SA", 0x0401),
    ("bg-BG", 0x0402),
    ("ca-ES", 0x0403),
    ("cs-CZ", 0x0405),
    ("da-DK", 0x0406),
    ("de-DE", 0x0407),
    ("de-CH", 0x0807),
    ("de-AT", 0x0C07),
    ("el-GR", 0x0408),
    ("fi-FI", 0x040B),
    ("fr-FR", 0x040C),
    ("fr-BE", 0x080C),
    ("fr-CA", 0x0C0C),
    ("fr-CH", 0x100C),
    ("he-IL", 0x040D),
    ("hu-HU", 0x040E),
    ("is-IS", 0x040F),
    ("it-IT", 0x0410),
    ("ja-JP", 0x0411),
    ("ko-KR", 0x0412),
    ("nl-NL", 0x0413),
    ("nb-NO", 0x0414),
    ("pl-PL", 0x0415),
    ("pt-BR", 0x0416),
    ("pt-PT", 0x0816),
    ("ro-RO", 0x0418),
    ("ru-RU", 0x0419),
    ("hr-HR", 0x041A),
    ("sk-SK", 0x041B),
    ("sv-SE", 0x041D),
    ("th-TH", 0x041E),
    ("tr-TR", 0x041F),
    ("id-ID", 0x0421),
    ("uk-UA", 0x0422),
    ("sl-SI", 0x0424),
    ("et-EE", 0x0425),
    ("lv-LV", 0x0426),
    ("lt-LT", 0x0427),
    ("fa-IR", 0x0429),
    ("vi-VN", 0x042A),
    ("zh-CN", 0x0804),
    ("zh-Hans", 0x0804),
    ("zh-TW", 0x0404),
    ("zh-Hant", 0x0404),
    ("zh-HK", 0x0C04),
    ("zh-SG", 0x1004),
    ("zh-MO", 0x1404),
    ("no", 0x0414),
    ("nn-NO", 0x0814),
    ("nl-BE", 0x0813),
    ("sv-FI", 0x081D),
    ("it-CH", 0x0810),
    ("fr-LU", 0x140C),
    ("fr-MC", 0x180C),
    ("de-LU", 0x1007),
    ("de-LI", 0x1407),
    ("en-JM", 0x2009),
    ("en-BZ", 0x2809),
    ("en-TT", 0x2C09),
    ("en-ZW", 0x3009),
    ("en-PH", 0x3409),
    ("en-HK", 0x3C09),
    ("en-MY", 0x4409),
    ("en-SG", 0x4809),
    ("ar-IQ", 0x0801),
    ("ar-EG", 0x0C01),
    ("ar-LY", 0x1001),
    ("ar-DZ", 0x1401),
    ("ar-MA", 0x1801),
    ("ar-TN", 0x1C01),
    ("ar-OM", 0x2001),
    ("ar-YE", 0x2401),
    ("ar-SY", 0x2801),
    ("ar-JO", 0x2C01),
    ("ar-LB", 0x3001),
    ("ar-KW", 0x3401),
    ("ar-AE", 0x3801),
    ("ar-BH", 0x3C01),
    ("ar-QA", 0x4001),
    ("ca-ES-valencia", 0x0803),
    ("ro-MD", 0x0818),
    ("ru-MD", 0x0819),
    ("rm-CH", 0x0417),
    ("hr-BA", 0x101A),
    ("bs-Latn-BA", 0x141A),
    ("sr-Cyrl-RS", 0x281A),
    ("sr-RS", 0x281A),
    ("sr-Latn-RS", 0x241A),
    ("sr-Latn", 0x241A),
    ("sr-Latn-CS", 0x081A),
    ("sr-Cyrl-CS", 0x0C1A),
    ("sr-Latn-BA", 0x181A),
    ("sr-Cyrl-BA", 0x1C1A),
    ("sr-Latn-ME", 0x2C1A),
    ("sr-Cyrl-ME", 0x301A),
    ("bs-Cyrl-BA", 0x201A),
    ("sq-AL", 0x041C),
    ("ur-PK", 0x0420),
    ("be-BY", 0x0423),
    ("tg-Cyrl-TJ", 0x0428),
    ("hy-AM", 0x042B),
    ("az-Latn-AZ", 0x042C),
    ("az-Cyrl-AZ", 0x082C),
    ("eu-ES", 0x042D),
    ("hsb-DE", 0x042E),
    ("dsb-DE", 0x082E),
    ("mk-MK", 0x042F),
    ("st-ZA", 0x0430),
    ("tn-ZA", 0x0432),
    ("xh-ZA", 0x0434),
    ("zu-ZA", 0x0435),
    ("af-ZA", 0x0436),
    ("ka-GE", 0x0437),
    ("fo-FO", 0x0438),
    ("hi-IN", 0x0439),
    ("mt-MT", 0x043A),
    ("se-NO", 0x043B),
    ("ga-IE", 0x083C),
    ("yi-001", 0x043D),
    ("ms-MY", 0x043E),
    ("kk-KZ", 0x043F),
    ("ky-KG", 0x0440),
    ("sw-KE", 0x0441),
    ("tk-TM", 0x0442),
    ("uz-Latn-UZ", 0x0443),
    ("uz-Cyrl-UZ", 0x0843),
    ("tt-RU", 0x0444),
    ("bn-IN", 0x0445),
    ("bn-BD", 0x0845),
    ("pa-IN", 0x0446),
    ("pa-Arab-PK", 0x0846),
    ("gu-IN", 0x0447),
    ("or-IN", 0x0448),
    ("ta-IN", 0x0449),
    ("te-IN", 0x044A),
    ("kn-IN", 0x044B),
    ("ml-IN", 0x044C),
    ("as-IN", 0x044D),
    ("mr-IN", 0x044E),
    ("sa-IN", 0x044F),
    ("mn-MN", 0x0450),
    ("bo-CN", 0x0451),
    ("cy-GB", 0x0452),
    ("km-KH", 0x0453),
    ("lo-LA", 0x0454),
    ("my-MM", 0x0455),
    ("gl-ES", 0x0456),
    ("kok-IN", 0x0457),
    ("si-LK", 0x045B),
    ("am-ET", 0x045E),
    ("ne-NP", 0x0461),
    ("fy-NL", 0x0462),
    ("ps-AF", 0x0463),
    ("fil-PH", 0x0464),
    ("dv-MV", 0x0465),
    ("ha-Latn-NG", 0x0468),
    ("yo-NG", 0x046A),
    ("nso-ZA", 0x046C),
    ("ba-RU", 0x046D),
    ("lb-LU", 0x046E),
    ("kl-GL", 0x046F),
    ("ig-NG", 0x0470),
    ("ti-ET", 0x0473),
    ("la-001", 0x0476),
    ("so-SO", 0x0477),
    ("br-FR", 0x047E),
    ("ug-CN", 0x0480),
    ("mi-NZ", 0x0481),
    ("oc-FR", 0x0482),
    ("co-FR", 0x0483),
    ("gsw-FR", 0x0484),
    ("rw-RW", 0x0487),
    ("gd-GB", 0x0491),
];

/// The number of the language `tag`; one with only a language, or a country this does not know,
/// is that of the first of its language.
pub(super) fn lcid(tag: &str) -> Option<u32> {
    let tag = tag.trim().replace('_', "-");
    let of = |t: &str| LANGUAGES.iter().find(|(name, _)| name.eq_ignore_ascii_case(t)).map(|(_, n)| *n);
    let language = |t: &str| t.split('-').next().unwrap_or_default().to_ascii_lowercase();
    // the way it is written is said between the language and the country, which may say it too
    let without =
        || tag.split_once('-').and_then(|(l, rest)| rest.split_once('-').filter(|(way, _)| way.len() == 4).map(|(_, c)| format!("{l}-{c}")));
    let shorter = || std::iter::successors(Some(tag.as_str()), |t| t.rsplit_once('-').map(|(t, _)| t)).find_map(of);
    of(&tag).or_else(|| of(&without()?)).or_else(shorter).or_else(|| {
        let wanted = language(&tag);
        LANGUAGES.iter().find(|(name, _)| !wanted.is_empty() && language(name) == wanted).map(|(_, n)| *n)
    })
}

pub(super) fn language(lcid: u32) -> Option<&'static str> {
    LANGUAGES.iter().find(|(_, n)| *n == lcid).map(|(name, _)| *name)
}

/// The names of Word's own styles that a file has in lower case, and their names here.
const STYLES: [(&str, &str); 19] = [
    ("caption", "Caption"),
    ("header", "Header"),
    ("footer", "Footer"),
    ("footnote text", "Footnote Text"),
    ("footnote reference", "Footnote Reference"),
    ("endnote text", "Endnote Text"),
    ("endnote reference", "Endnote Reference"),
    ("annotation text", "Annotation Text"),
    ("annotation reference", "Annotation Reference"),
    ("annotation subject", "Annotation Subject"),
    ("table of figures", "Table of Figures"),
    ("normal indent", "Normal Indent"),
    ("line number", "Line Number"),
    ("page number", "Page Number"),
    ("index heading", "Index Heading"),
    ("envelope address", "Envelope Address"),
    ("envelope return", "Envelope Return"),
    ("toa heading", "TOA Heading"),
    ("table of authorities", "Table of Authorities"),
];
const NUMBERED: [(&str, &str); 3] = [("heading ", "Heading "), ("toc ", "TOC "), ("index ", "Index ")];

fn with_digit<'a>(name: &'a str, start: &str) -> Option<&'a str> {
    let (head, digit) = name.split_at_checked(start.len())?;
    (head.eq_ignore_ascii_case(start) && matches!(digit.as_bytes(), [b'1'..=b'9'])).then_some(digit)
}

/// The name in a file of the style `name`.
pub(super) fn style_in_file(name: &str) -> String {
    if let Some((file, _)) = STYLES.iter().find(|(_, ours)| *ours == name) {
        return (*file).to_string();
    }
    let numbered =
        NUMBERED.iter().find_map(|(file, ours)| name.starts_with(ours).then(|| with_digit(name, ours)).flatten().map(|d| format!("{file}{d}")));
    numbered.unwrap_or_else(|| name.to_string())
}

/// The level of the outline that the headings of the style `name` are of, from none.
pub(super) fn heading(name: &str) -> Option<u8> {
    with_digit(name, "heading ").and_then(|digit| digit.parse::<u8>().ok()).map(|level| level - 1)
}

/// The name here of the style a file calls `name`.
pub(super) fn style_here(name: &str) -> String {
    if let Some((_, ours)) = STYLES.iter().find(|(file, _)| file.eq_ignore_ascii_case(name)) {
        return (*ours).to_string();
    }
    let numbered = NUMBERED.iter().find_map(|(file, ours)| with_digit(name, file).map(|d| format!("{ours}{d}")));
    numbered.unwrap_or_else(|| name.to_string())
}

/// Whether every document has a style of this name.
pub(super) fn is_builtin(name: &str) -> bool {
    let known = |ours: &str| ours.eq_ignore_ascii_case(name);
    known("Normal") || STYLES.iter().any(|(_, ours)| known(ours)) || NUMBERED.iter().any(|(_, start)| with_digit(name, start).is_some())
}

/// The kinds of line, by the word that says each.
pub(super) const LINES: [(&str, BorderStyle); 18] = [
    ("brdrs", BorderStyle::Single),
    ("brdrnone", BorderStyle::None),
    ("brdrdb", BorderStyle::Double),
    ("brdrdot", BorderStyle::Dotted),
    ("brdrdash", BorderStyle::Dashed),
    ("brdrth", BorderStyle::Thick),
    ("brdrtriple", BorderStyle::Triple),
    ("brdrdashd", BorderStyle::DotDash),
    ("brdrwavy", BorderStyle::Wave),
    ("brdrtnthsg", BorderStyle::ThinThickSmallGap),
    ("brdrthtnsg", BorderStyle::ThickThinSmallGap),
    ("brdrtnthtnsg", BorderStyle::ThinThickThinSmallGap),
    ("brdrtnthmg", BorderStyle::ThinThickMediumGap),
    ("brdrthtnmg", BorderStyle::ThickThinMediumGap),
    ("brdrtnthtnmg", BorderStyle::ThinThickThinMediumGap),
    ("brdrtnthlg", BorderStyle::ThinThickLargeGap),
    ("brdrthtnlg", BorderStyle::ThickThinLargeGap),
    ("brdrtnthtnlg", BorderStyle::ThinThickThinLargeGap),
];
/// Kinds of line that are drawn as another.
const LINES_LIKE: [(&str, BorderStyle); 13] = [
    ("brdrhair", BorderStyle::Single),
    ("brdrsh", BorderStyle::Single),
    ("brdrinset", BorderStyle::Single),
    ("brdroutset", BorderStyle::Single),
    ("brdremboss", BorderStyle::Single),
    ("brdrengrave", BorderStyle::Single),
    ("brdrframe", BorderStyle::Single),
    ("brdrdashsm", BorderStyle::Dashed),
    ("brdrdashdd", BorderStyle::DotDash),
    ("brdrdashdotstr", BorderStyle::DotDash),
    ("brdrwavydb", BorderStyle::Wave),
    ("brdrnil", BorderStyle::None),
    ("brdrtbl", BorderStyle::None),
];

pub(super) fn line_word(style: BorderStyle) -> &'static str {
    LINES.iter().find(|(_, s)| *s == style).map_or("brdrs", |(w, _)| w)
}

pub(super) fn line_style(word: &str) -> Option<BorderStyle> {
    LINES.iter().chain(&LINES_LIKE).find(|(w, _)| *w == word).map(|(_, s)| *s)
}

pub(super) const UNDERLINES: [(&str, Underline); 11] = [
    ("ul", Underline::Single),
    ("ulw", Underline::Words),
    ("uldb", Underline::Double),
    ("ulth", Underline::Thick),
    ("uld", Underline::Dotted),
    ("uldash", Underline::Dash),
    ("uldashd", Underline::DotDash),
    ("uldashdd", Underline::DotDotDash),
    ("ulwave", Underline::Wave),
    ("ululdbwave", Underline::DoubleWave),
    ("ulnone", Underline::None),
];
const UNDERLINES_LIKE: [(&str, Underline); 7] = [
    ("ulldash", Underline::Dash),
    ("ulthd", Underline::Dotted),
    ("ulthdash", Underline::Dash),
    ("ulthldash", Underline::Dash),
    ("ulthdashd", Underline::DotDash),
    ("ulthdashdd", Underline::DotDotDash),
    ("ulhwave", Underline::Wave),
];

pub(super) fn underline_word(kind: Underline) -> &'static str {
    UNDERLINES.iter().find(|(_, k)| *k == kind).map_or("ul", |(w, _)| w)
}

pub(super) fn underline(word: &str) -> Option<Underline> {
    UNDERLINES.iter().chain(&UNDERLINES_LIKE).find(|(w, _)| *w == word).map(|(_, k)| *k)
}

pub(super) const EMPHASIS: [(&str, EmphasisMark); 5] = [
    ("accnone", EmphasisMark::None),
    ("accdot", EmphasisMark::Dot),
    ("acccomma", EmphasisMark::Comma),
    ("acccircle", EmphasisMark::Circle),
    ("accunderdot", EmphasisMark::UnderDot),
];

/// What a document may still be changed in, with the number and the word of each.
pub(super) const PROTECTIONS: [(&str, u8, &str); 4] =
    [("trackedChanges", 0, "revprot"), ("comments", 1, "annotprot"), ("forms", 2, "formprot"), ("readOnly", 3, "readprot")];

/// The kinds of number of a list (`\levelnfcN`), and the end of the word that says each for the
/// numbers of pages and notes.
pub(super) const NUMBERS: [(&str, NumFormat); 10] = [
    ("dec", NumFormat::Decimal),
    ("ucrm", NumFormat::UpperRoman),
    ("lcrm", NumFormat::LowerRoman),
    ("ucltr", NumFormat::UpperLetter),
    ("lcltr", NumFormat::LowerLetter),
    ("cnum", NumFormat::DecimalEnclosedCircle),
    ("chosung", NumFormat::Chosung),
    ("ganada", NumFormat::Ganada),
    ("dbnum", NumFormat::ChineseCounting),
    ("dbnumd", NumFormat::IdeographDigital),
];
/// The same for notes, which say four of them another way.
pub(super) const NOTE_NUMBERS: [(&str, NumFormat); 6] = [
    ("ar", NumFormat::Decimal),
    ("ruc", NumFormat::UpperRoman),
    ("rlc", NumFormat::LowerRoman),
    ("auc", NumFormat::UpperLetter),
    ("alc", NumFormat::LowerLetter),
    ("chi", NumFormat::Chicago),
];

pub(super) fn level_number(format: NumFormat) -> u32 {
    if format == NumFormat::None {
        return 255;
    }
    // The first 0x28 are in the order of their codes; the others have one of their own.
    let others = [(NumFormat::KoreanDigital, 41), (NumFormat::KoreanCounting, 42), (NumFormat::RussianLower, 58), (NumFormat::RussianUpper, 59)];
    let ours = NumFormat::ALL.iter().take(0x28).position(|f| *f == format).and_then(|i| u32::try_from(i).ok());
    ours.or_else(|| others.iter().find(|(f, _)| *f == format).map(|(_, n)| *n)).unwrap_or(0)
}

pub(super) fn level_format(code: i32) -> NumFormat {
    match code {
        255 => NumFormat::None,
        41 => NumFormat::KoreanDigital,
        42 => NumFormat::KoreanCounting,
        57 => NumFormat::NumberInDash,
        58 => NumFormat::RussianLower,
        59 => NumFormat::RussianUpper,
        _ => usize::try_from(code).ok().and_then(|i| NumFormat::ALL.iter().take(0x28).nth(i).copied()).unwrap_or(NumFormat::Decimal),
    }
}

/// The kinds of shape, by their number (`shapeType`).
const SHAPES: [(u32, ShapeKind); 25] = [
    (1, ShapeKind::Rectangle),
    (2, ShapeKind::RoundedRectangle),
    (3, ShapeKind::Ellipse),
    (4, ShapeKind::Diamond),
    (5, ShapeKind::Triangle),
    (6, ShapeKind::RightTriangle),
    (12, ShapeKind::Star),
    (13, ShapeKind::Arrow),
    (20, ShapeKind::Line),
    (32, ShapeKind::StraightConnector),
    (34, ShapeKind::ElbowConnector),
    (38, ShapeKind::CurvedConnector),
    (66, ShapeKind::ArrowLeft),
    (67, ShapeKind::ArrowDown),
    (68, ShapeKind::ArrowUp),
    (74, ShapeKind::Heart),
    (124, ShapeKind::FlowchartOr),
    (202, ShapeKind::TextBox),
    (0, ShapeKind::Freeform),
    (1, ShapeKind::Frame),
    // the ones with more bends, or with fewer
    (35, ShapeKind::ElbowConnector),
    (36, ShapeKind::ElbowConnector),
    (37, ShapeKind::CurvedConnector),
    (39, ShapeKind::CurvedConnector),
    (40, ShapeKind::CurvedConnector),
];

pub(super) fn shape_number(kind: ShapeKind) -> u32 {
    SHAPES.iter().find(|(_, k)| *k == kind).map_or(1, |(n, _)| *n)
}

pub(super) fn shape_kind(number: i64) -> Option<ShapeKind> {
    SHAPES.iter().find(|(n, _)| i64::from(*n) == number).map(|(_, k)| *k)
}

/// The shapes that only the gallery of presets has, by their number.
pub(super) const PRESETS: [(u32, &str); 127] = [
    (7, "parallelogram"),
    (9, "hexagon"),
    (10, "octagon"),
    (11, "plus"),
    (15, "homePlate"),
    (16, "cube"),
    (17, "wedgeRoundRectCallout"),
    (18, "star16"),
    (19, "arc"),
    (21, "plaque"),
    (22, "can"),
    (23, "donut"),
    (33, "bentConnector2"),
    (41, "callout1"),
    (42, "callout2"),
    (43, "callout3"),
    (44, "accentCallout1"),
    (45, "accentCallout2"),
    (46, "accentCallout3"),
    (47, "borderCallout1"),
    (48, "borderCallout2"),
    (49, "borderCallout3"),
    (50, "accentBorderCallout1"),
    (51, "accentBorderCallout2"),
    (52, "accentBorderCallout3"),
    (53, "ribbon"),
    (54, "ribbon2"),
    (55, "chevron"),
    (56, "pentagon"),
    (57, "noSmoking"),
    (58, "star8"),
    (59, "star16"),
    (60, "star32"),
    (61, "wedgeRectCallout"),
    (62, "wedgeRoundRectCallout"),
    (63, "wedgeEllipseCallout"),
    (64, "wave"),
    (65, "foldedCorner"),
    (69, "leftRightArrow"),
    (70, "upDownArrow"),
    (71, "irregularSeal1"),
    (72, "irregularSeal2"),
    (73, "lightningBolt"),
    (76, "quadArrow"),
    (77, "leftArrowCallout"),
    (78, "rightArrowCallout"),
    (79, "upArrowCallout"),
    (80, "downArrowCallout"),
    (81, "leftRightArrowCallout"),
    (82, "upDownArrowCallout"),
    (83, "quadArrowCallout"),
    (84, "bevel"),
    (85, "leftBracket"),
    (86, "rightBracket"),
    (87, "leftBrace"),
    (88, "rightBrace"),
    (89, "leftUpArrow"),
    (90, "bentUpArrow"),
    (91, "bentArrow"),
    (92, "star24"),
    (93, "stripedRightArrow"),
    (94, "notchedRightArrow"),
    (95, "blockArc"),
    (96, "smileyFace"),
    (97, "verticalScroll"),
    (98, "horizontalScroll"),
    (99, "circularArrow"),
    (100, "circularArrow"),
    (101, "uturnArrow"),
    (102, "curvedRightArrow"),
    (103, "curvedLeftArrow"),
    (104, "curvedUpArrow"),
    (105, "curvedDownArrow"),
    (106, "cloudCallout"),
    (107, "ellipseRibbon"),
    (108, "ellipseRibbon2"),
    (109, "flowChartProcess"),
    (110, "flowChartDecision"),
    (111, "flowChartInputOutput"),
    (112, "flowChartPredefinedProcess"),
    (113, "flowChartInternalStorage"),
    (114, "flowChartDocument"),
    (115, "flowChartMultidocument"),
    (116, "flowChartTerminator"),
    (117, "flowChartPreparation"),
    (118, "flowChartManualInput"),
    (119, "flowChartManualOperation"),
    (120, "flowChartConnector"),
    (121, "flowChartPunchedCard"),
    (122, "flowChartPunchedTape"),
    (123, "flowChartSummingJunction"),
    (125, "flowChartCollate"),
    (126, "flowChartSort"),
    (127, "flowChartExtract"),
    (128, "flowChartMerge"),
    (129, "flowChartOfflineStorage"),
    (130, "flowChartOnlineStorage"),
    (131, "flowChartMagneticTape"),
    (132, "flowChartMagneticDisk"),
    (133, "flowChartMagneticDrum"),
    (134, "flowChartDisplay"),
    (135, "flowChartDelay"),
    (176, "flowChartAlternateProcess"),
    (177, "flowChartOffpageConnector"),
    (178, "callout1"),
    (179, "accentCallout1"),
    (180, "borderCallout1"),
    (181, "accentBorderCallout1"),
    (182, "leftRightUpArrow"),
    (183, "sun"),
    (184, "moon"),
    (185, "bracketPair"),
    (186, "bracePair"),
    (187, "star4"),
    (188, "doubleWave"),
    (189, "actionButtonBlank"),
    (190, "actionButtonHome"),
    (191, "actionButtonHelp"),
    (192, "actionButtonInformation"),
    (193, "actionButtonForwardNext"),
    (194, "actionButtonBackPrevious"),
    (195, "actionButtonEnd"),
    (196, "actionButtonBeginning"),
    (197, "actionButtonReturn"),
    (198, "actionButtonDocument"),
    (199, "actionButtonSound"),
    (200, "actionButtonMovie"),
];

pub(super) fn preset_number(name: &str) -> Option<u32> {
    PRESETS.iter().find(|(_, n)| *n == name).map(|(i, _)| *i)
}

pub(super) fn preset_name(number: i64) -> Option<&'static str> {
    PRESETS.iter().find(|(n, _)| i64::from(*n) == number).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways() {
        for (tag, n) in [("en-US", 1033), ("es-MX", 2058), ("es-ES", 3082), ("ja-JP", 1041)] {
            assert_eq!((lcid(tag), language(n)), (Some(n), Some(tag)));
        }
        assert_eq!((lcid("es_mx"), lcid("fr"), lcid("de-XX"), lcid("xx"), lcid("")), (Some(2058), Some(1036), Some(1031), None, None));
        // Chinese is that of China unless something says another
        assert_eq!((lcid("zh"), lcid("zh-Hans-CN"), lcid("zh-Hant-TW"), lcid("zh-TW")), (Some(2052), Some(2052), Some(1028), Some(1028)));
        assert_eq!(
            (lcid("zh-Hant-HK"), lcid("zh-Hant-MO"), lcid("zh-Hans-SG"), lcid("zh-Hant-XX")),
            (Some(3076), Some(5124), Some(4100), Some(1028))
        );
        assert_eq!((lcid("sr-RS"), lcid("sr-Latn-RS"), lcid("hi-IN"), lcid("af-ZA")), (Some(10266), Some(9242), Some(1081), Some(1078)));
        assert_eq!(
            (lcid("sr-Latn-BA"), lcid("sr-Cyrl-BA"), lcid("sr-Latn-XX"), lcid("ca-ES-valencia")),
            (Some(6170), Some(7194), Some(9242), Some(2051))
        );
        let twice = LANGUAGES.iter().enumerate().filter(|(i, (tag, _))| LANGUAGES.iter().take(*i).any(|(t, _)| t == tag));
        assert_eq!(twice.map(|(_, (tag, _))| *tag).collect::<Vec<_>>(), ["es-ES"]);
        assert_eq!(language(1034), Some("es-ES"), "Spanish in its old order");
        for (ours, file) in
            [("Heading 3", "heading 3"), ("TOC 1", "toc 1"), ("Footnote Text", "footnote text"), ("Title", "Title"), ("My Own", "My Own")]
        {
            assert_eq!((style_in_file(ours).as_str(), style_here(file).as_str()), (file, ours));
        }
        assert_eq!(
            (style_here("Heading 3"), style_here("heading 10"), style_here("headingé")),
            ("Heading 3".into(), "heading 10".into(), "headingé".into())
        );
        for (word, style) in LINES {
            assert_eq!((line_word(style), line_style(word)), (word, Some(style)));
        }
        for (word, kind) in UNDERLINES {
            assert_eq!((underline_word(kind), underline(word)), (word, Some(kind)));
        }
        for (format, code) in
            [(NumFormat::Decimal, 0), (NumFormat::LowerRoman, 2), (NumFormat::Bullet, 23), (NumFormat::DecimalZero, 22), (NumFormat::None, 255)]
        {
            assert_eq!((level_number(format), level_format(code as i32)), (code, format));
        }
        assert_eq!((level_format(-1), level_format(999)), (NumFormat::Decimal, NumFormat::Decimal));
        assert_eq!((shape_number(ShapeKind::Star), shape_kind(12), shape_kind(1)), (12, Some(ShapeKind::Star), Some(ShapeKind::Rectangle)));
        let unknown: Vec<_> = PRESETS.iter().filter(|(_, name)| wordcraft_doc::preset::index_of(name).is_none()).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
        assert!(PRESETS.iter().all(|(n, _)| preset_name(i64::from(*n)).is_some()));
    }
}
