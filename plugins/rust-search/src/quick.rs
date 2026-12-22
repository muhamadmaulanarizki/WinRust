//! Instant rows of the search card, shown above the file results: a calculator, Windows tools and settings by name, the
//! commands of the user's mods, `kill <name>` for running programs. A row is one string
//! "\u{1}title\u{1}subtitle\u{1}glyph\u{1}action" so it travels in the same list as the file paths.
use winrust_common::{mods::{self, Mod}, proc::PortEntry, t, tf};

pub const TAG: char = '\u{1}';
/// The command of a script mod's hotkey or search command: "rhai:<script>:<h|c><index>" (rs-launcher calls the closure).
pub const SCRIPT: &str = "rhai:";

pub fn row(title: &str, sub: &str, glyph: &str, act: &str) -> String {
    // the fields come from mods too: a TAG inside one would shift the next into the action
    let clean = |s: &str| s.chars().filter(|&c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect::<String>();
    let (title, sub, glyph, act) = (clean(title), clean(sub), clean(glyph), clean(act));
    format!("{TAG}{title}{TAG}{sub}{TAG}{glyph}{TAG}{act}")
}

/// (title, subtitle, glyph, action) of an instant row; None for a file path.
pub fn split(r: &str) -> Option<(&str, &str, &str, &str)> {
    let mut it = r.strip_prefix(TAG)?.splitn(4, TAG);
    Some((it.next()?, it.next()?, it.next()?, it.next()?))
}

#[cfg(test)]
fn answers_for_language(q: &str, mods: &[Mod], procs: impl FnOnce() -> Vec<(u32, String)>, lang: winrust_common::Lang) -> Vec<String> {
    answers_with_lang(q, mods, procs, Vec::new, Vec::new, lang)
}

#[allow(dead_code)]
pub fn answers(q: &str, mods: &[Mod], procs: impl FnOnce() -> Vec<(u32, String)>) -> Vec<String> {
    answers_with(q, mods, procs, Vec::new, Vec::new)
}

pub fn answers_with(
    q: &str,
    mods: &[Mod],
    procs: impl FnOnce() -> Vec<(u32, String)>,
    ports: impl FnOnce() -> Vec<PortEntry>,
    clips: impl FnOnce() -> Vec<String>,
) -> Vec<String> {
    answers_with_lang(q, mods, procs, ports, clips, winrust_common::lang!())
}

fn answers_with_lang(
    q: &str,
    mods: &[Mod],
    procs: impl FnOnce() -> Vec<(u32, String)>,
    ports: impl FnOnce() -> Vec<PortEntry>,
    clips: impl FnOnce() -> Vec<String>,
    lang: winrust_common::Lang,
) -> Vec<String> {
    let q = q.trim();
    let ql = q.to_lowercase();
    let mut v = vec![];
    // the mod store: "mods", "мод", "store", "магазин"
    let first = ql.split(' ').next().unwrap_or("");
    if ["mod", "mods", "мод", "моды", "модов", "моди", "модів", "store", "магазин"].contains(&first) {
        store_rows(&mut v);
        return v;
    }
    if ["issue", "report", "баг", "ошибка", "проблема", "issue"].contains(&first) {
        v.push(row(t!("Сообщить о проблеме", "Report an issue", ja: "問題を報告", pt: "Reportar problema", zh: "报告问题", cs: "Nahlásit problém", es: "Informar de un problema", de: "Problem melden", fr: "Signaler un problème", tr: "Sorun bildir", tw: "回報問題", ko: "문제 신고", uk: "Повідомити про проблему"), t!("Откроет GitHub с заполненным шаблоном", "Opens GitHub with a filled-in template", ja: "テンプレート付きで GitHub を開く", pt: "Abre o GitHub com um modelo preenchido", zh: "打开 GitHub 并填写模板", cs: "Otevře GitHub s předvyplněnou šablonou", es: "Abre GitHub con una plantilla rellenada", de: "Öffnet GitHub mit einer ausgefüllten Vorlage", fr: "Ouvre GitHub avec un modèle prérempli", tr: "GitHub’ı doldurulmuş bir şablonla açar", tw: "開啟 GitHub 並填入範本", ko: "채워진 템플릿으로 GitHub를 엽니다", uk: "Відкриє GitHub із заповненим шаблоном"), "\u{E90F}", "issue"));
        return v;
    }
    if ["app", "apps", "приложение", "приложения", "магазин приложений"].contains(&first) {
        v.push(row(t!("Магазин приложений", "App store", ja: "アプリストア", pt: "Loja de apps", zh: "应用商店", cs: "Obchod s aplikacemi", es: "Tienda de apps", de: "App-Store", fr: "Boutique d’applications", tr: "Uygulama mağazası", tw: "應用程式商店", ko: "앱 스토어", uk: "Магазин застосунків"), t!("Одобренные проекты WinRust", "Approved WinRust projects", ja: "承認済み WinRust プロジェクト", pt: "Projetos WinRust aprovados", zh: "已批准的 WinRust 项目", cs: "Schválené projekty WinRust", es: "Proyectos aprobados de WinRust", de: "Freigegebene WinRust-Projekte", fr: "Projets WinRust approuvés", tr: "Onaylanmış WinRust projeleri", tw: "已核准的 WinRust 專案", ko: "승인된 WinRust 프로젝트", uk: "Схвалені проєкти WinRust"), "\u{E719}", "apps"));
        return v;
    }
    if let Some(x) = calc(q) {
        let s = num(x);
        v.push(row(&format!("= {s}"), t!("Калькулятор  ·  ↵ копировать", "Calculator  ·  ↵ copy", ja: "電卓  ·  ↵ コピー", pt: "Calculadora  ·  ↵ copiar", zh: "计算器  ·  ↵ 复制", es: "Calculadora  ·  ↵ copiar", de: "Rechner  ·  ↵ kopieren", fr: "Calculatrice  ·  ↵ copier", tr: "Hesap makinesi · kopyalamak için Enter", tw: "小算盤  ·  ↵ 複製", uk: "Калькулятор  ·  ↵ копіювати", id: "Kalkulator  ·  ↵ salin"), "\u{E8EF}", &format!("copy:{s}")));
    } else if let Some((title, sub, copy_val)) = convert(q) {
        v.push(row(&title, &sub, "\u{E8EF}", &format!("copy:{copy_val}")));
    }
    if ql == "cb" || ql == "clip" || ql.starts_with("cb ") || ql.starts_with("clip ") {
        let needle = ql.split_once(' ').map_or("", |x| x.1.trim());
        for item in clips().into_iter().filter(|c| needle.is_empty() || c.to_lowercase().contains(needle)).take(10) {
            let clean = item.replace(TAG, " ");
            let one_line: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
            let preview: String = if one_line.chars().count() > 72 {
                format!("{}…", one_line.chars().take(71).collect::<String>())
            } else {
                one_line
            };
            if !preview.is_empty() {
                v.push(row(&preview, t!("Буфер обмена  ·  ↵ копировать", "Clipboard  ·  ↵ copy", id: "Clipboard  ·  ↵ salin"), "\u{E77F}", &format!("copy:{clean}")));
            }
        }
        return v;
    }
    if let Some(port_q) = ql.strip_prefix("port ").map(str::trim).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        let exact = port_q.parse::<u16>().ok();
        let all_ports = ports();
        let proc_map: std::collections::HashMap<u32, String> = procs().into_iter().collect();
        let mut matches: Vec<PortEntry> = all_ports
            .iter()
            .copied()
            .filter(|e| exact.is_some_and(|p| e.port == p))
            .collect();
        if matches.is_empty() {
            matches = all_ports
                .into_iter()
                .filter(|e| e.port.to_string().starts_with(port_q))
                .collect();
        }
        for e in matches.into_iter().take(8) {
            let pname = proc_map.get(&e.pid).map_or("process", String::as_str);
            let title = tf!("Завершить {pname} ({} :{})", "End {pname} ({} :{})", id: "Akhiri {pname} ({} :{})", e.proto, e.port);
            v.push(row(&title, &format!("PID {} · ↵ kill", e.pid), "\u{E711}", &format!("kill:{}", e.pid)));
        }
        return v;
    }
    if let Some(name) = ql.strip_prefix("kill ").map(str::trim).filter(|n| !n.is_empty()) {
        let mut p: Vec<(u32, String)> = procs().into_iter().filter(|(pid, n)| *pid > 4 && n.to_lowercase().contains(name)).collect();
        p.sort_by_key(|a| a.1.to_lowercase());
        for (pid, n) in p.into_iter().take(6) {
            v.push(row(&tf!("Завершить {n}", "End {n}", ja: "{n} を終了", pt: "Encerrar {n}", zh: "结束 {n}", es: "Finalizar {n}", de: "{n} beenden", fr: "Fin {n}", tr: "{n} işlemini sonlandır", tw: "結束 {n}", uk: "Завершити {n}"), &format!("PID {pid}"), "\u{E711}", &format!("kill:{pid}")));
        }
        return v;
    }
    let query_len = ql.chars().count();
    // A whole tool name can be two Han characters (for example Terminal in Chinese).
    // Keep the three-character minimum for ordinary prefixes and mod commands.
    let short_ideographs = query_len == 2 && ql.chars().all(|c| matches!(c,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{2ffff}' | '\u{30000}'..='\u{323af}'));
    if query_len < 3 && !short_ideographs {
        return v;
    }
    for m in mods.iter().filter(|_| query_len >= 3) {
        if let Mod::Command { name, cmd } = m {
            if name.to_lowercase().contains(&ql) {
                let shown = if cmd.starts_with(SCRIPT) { "" } else { cmd.as_str() }; // a script mod's command is its own name
                v.push(row(name, &tf!("Мод  ·  {shown}", "Mod  ·  {shown}", ja: "MOD  ·  {shown}", pt: "Mod  ·  {shown}", zh: "模组  ·  {shown}", tr: "Mod · {shown}", tw: "模組  ·  {shown}", uk: "Мод  ·  {shown}"), "\u{EA86}", &format!("run:{cmd}")));
            }
        }
    }
    // wintools has its own Start Menu entry for these: keep Windows' row only when the command itself is typed
    let ours = !cfg!(test) && std::env::var_os("ProgramFiles").is_some_and(|p| std::path::Path::new(&p).join(r"wintools\wintools.exe").is_file());
    let replaced = |c: &str| ["notepad", "calc", "regedit", "devmgmt.msc", "diskmgmt.msc", "eventvwr.msc"].contains(&c);
    let description = |k: &(&'static str, &'static str, &'static str, &'static str, &'static str, &'static str)| {
        use winrust_common::Lang;
        winrust_common::tables::text(lang, k.2).unwrap_or(match lang {
            Lang::Ru => k.1,
            Lang::Ja => k.3,
            Lang::Pt => k.4,
            Lang::Zh => k.5,
            _ => k.2,
        })
    };
    // These destinations are suggestions for Rust Search, not Run history presets.
    const SETTINGS: &[(&str, &str, &str, &str, &str, &str)] = &[
        ("ms-settings:regionlanguage", "Язык и регион", "Language and region", "言語と地域", "Idioma e região", "语言和区域"),
        ("ms-settings:dateandtime", "Дата и время, часовой пояс", "Date and time, time zone", "日付と時刻、タイム ゾーン", "Data e hora, fuso horário", "日期和时间、时区"),
    ];
    // For a short localized Settings query, rank the Settings home above its individual pages and legacy applets.
    let settings_home = short_ideographs
        .then(|| crate::run::KNOWN.iter().find(|k| k.0 == "ms-settings:"))
        .flatten();
    let known = settings_home.into_iter()
        .chain(crate::run::KNOWN.iter().chain(SETTINGS).filter(|k| settings_home.is_none_or(|home| k.0 != home.0)))
        .filter(|k| !(ours && replaced(k.0) && !k.0.starts_with(&ql))).filter(|k| {
        let d = description(k).to_lowercase();
        d.contains(&ql) || (!short_ideographs && (k.2.to_lowercase().contains(&ql) || k.0.to_lowercase().starts_with(&ql)))
    });
    for k in known.take(3) {
        v.push(row(description(k), k.0, "\u{E756}", &format!("run:{}", k.0)));
    }
    v
}

/// A store action: (install?, checked by a moderator?, file) from "modadd:v:file" / "moddel:u:file" (the store window).
pub fn store_act(act: &str) -> Option<(bool, bool, &str)> {
    let (add, rest) = act.strip_prefix("modadd:").map(|r| (true, r)).or_else(|| act.strip_prefix("moddel:").map(|r| (false, r)))?;
    let (v, file) = rest.split_once(':')?;
    Some((add, v == "v", file))
}

/// "mods" in the search card: the store opens in its own window; the folder and the how-to are one Enter away too.
fn store_rows(v: &mut Vec<String>) {
    v.push(row(t!("Открыть магазин модов", "Open the mod store", ja: "MOD ストアを開く", pt: "Abrir a loja de mods", zh: "打开模组商店", es: "Abrir la tienda de mods", de: "Mod-Store öffnen", fr: "Ouvrir la boutique de mods", tr: "Mod mağazasını aç", tw: "開啟模組商店", uk: "Відкрити магазин модів"), t!("Фишки от сообщества, проверенные модератором", "Features from the community, checked by a moderator", ja: "コミュニティ製の機能、モデレーター確認済み", pt: "Recursos da comunidade, verificados por um moderador", zh: "社区制作的功能，经审核员审核", es: "Funciones de la comunidad, revisadas por un moderador", de: "Funktionen aus der Community, von einem Moderator geprüft", fr: "Fonctionnalités proposées par la communauté et vérifiées par un modérateur", tr: "Topluluk özellikleri, moderatör kontrolünden geçmiş", tw: "社群製作的功能，經審核員審查", uk: "Фішки від спільноти, перевірені модератором"), "\u{E719}", "store"));
    v.push(row(t!("Папка модов", "Mods folder", ja: "MOD フォルダー", pt: "Pasta de mods", zh: "模组文件夹", es: "Carpeta de mods", de: "Mods-Ordner", fr: "Dossier des mods", tr: "Mod klasörü", tw: "模組資料夾", uk: "Тека модів"), r"%APPDATA%\WinRust\mods", "\u{E838}", "mods"));
    v.push(row(t!("Сделать свой мод", "Make your own mod", ja: "自分の MOD を作る", pt: "Criar seu próprio mod", zh: "制作自己的模组", es: "Crea tu propio mod", de: "Eigenen Mod erstellen", fr: "Créez votre propre mod", tr: "Kendi modunu yap", tw: "製作自己的模組", uk: "Створити власний мод"), t!("Формат и как добавить его в магазин", "The format and how to add it to the store", ja: "形式とストアへの追加方法", pt: "O formato e como adicioná-lo à loja", zh: "格式以及如何加入商店", es: "El formato y cómo añadirlo a la tienda", de: "Das Format und wie man ihn zum Store hinzufügt", fr: "Le format et la procédure pour l’ajouter à la boutique", tr: "Biçim ve mağazaya ekleme rehberi", tw: "格式與如何新增至商店", uk: "Формат і як додати його до крамниці"), "\u{E70F}", &format!("run:{}", mods::HOWTO)));
}

/// The text as arithmetic (+ - * / % ^, parentheses, decimal point or comma), when it has at least one operator.
pub fn calc(s: &str) -> Option<f64> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).map(|c| match c { ',' => '.', '×' | 'x' => '*', '÷' => '/', c => c }).collect();
    let ops = t.iter().skip(1).any(|c| "+-*/%^".contains(*c));
    if !ops || !t.iter().any(char::is_ascii_digit) || !t.iter().all(|c| c.is_ascii_digit() || "+-*/%^().".contains(*c)) {
        return None;
    }
    let mut p = Parser { t: &t, i: 0 };
    let v = p.sum()?;
    (p.i == t.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    t: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.product()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c @ ('*' | '/' | '%')) = self.peek() {
            self.i += 1;
            let r = self.power()?;
            v = match c { '*' => v * r, '/' => v / r, _ => v % r };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            return Some(b.powf(self.power()?)); // right-associative
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => { self.i += 1; Some(-self.unary()?) }
            '+' => { self.i += 1; self.unary() }
            '(' => {
                self.i += 1;
                let v = self.sum()?;
                (self.peek() == Some(')')).then(|| self.i += 1)?;
                Some(v)
            }
            _ => {
                let st = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                self.t[st..self.i].iter().collect::<String>().parse().ok()
            }
        }
    }
}

/// 4 → "4", 0.1+0.2 → "0.3": at most 10 decimals, trailing zeros dropped.
fn num(x: f64) -> String {
    let s = format!("{x:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Quick hex/binary base conversion and common unit conversions (`1024 mb to gb`, `100 km to mi`, `30 c to f`).
pub fn convert(s: &str) -> Option<(String, String, String)> {
    let t = s.trim();
    let tl = t.to_lowercase();
    if let Some(hex) = tl.strip_prefix("0x").filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit())) {
        let v = u64::from_str_radix(hex, 16).ok()?;
        let copy = v.to_string();
        return Some((format!("= {v} (0b{v:b})"), "Hex  ·  ↵ copy".into(), copy));
    }
    if let Some(bin) = tl.strip_prefix("0b").filter(|b| !b.is_empty() && b.chars().all(|c| c == '0' || c == '1')) {
        let v = u64::from_str_radix(bin, 2).ok()?;
        let copy = v.to_string();
        return Some((format!("= {v} (0x{v:X})"), "Binary  ·  ↵ copy".into(), copy));
    }
    let (lhs, to_raw) = tl.split_once(" to ").or_else(|| tl.split_once(" -> "))?;
    let lhs = lhs.trim();
    let to = to_raw.trim();
    let split_idx = lhs.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',' && c != '-' && c != '+')?;
    let val: f64 = lhs[..split_idx].trim().replace(',', ".").parse().ok()?;
    let from = lhs[split_idx..].trim();
    if !val.is_finite() || from.is_empty() || to.is_empty() {
        return None;
    }

    let res = convert_unit(val, from, to)?;
    let out = num(res);
    let unit = to.to_uppercase();
    Some((format!("= {out} {unit}"), "Converter  ·  ↵ copy".into(), out))
}

fn convert_unit(val: f64, from: &str, to: &str) -> Option<f64> {
    let data = |u: &str| -> Option<f64> {
        match u {
            "b" | "byte" | "bytes" => Some(1.0),
            "kb" | "kib" => Some(1024.0),
            "mb" | "mib" => Some(1024.0 * 1024.0),
            "gb" | "gib" => Some(1024.0 * 1024.0 * 1024.0),
            "tb" | "tib" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
            _ => None,
        }
    };
    if let (Some(a), Some(b)) = (data(from), data(to)) {
        return Some(val * a / b);
    }
    let len = |u: &str| -> Option<f64> {
        match u {
            "mm" => Some(0.001),
            "cm" => Some(0.01),
            "m" => Some(1.0),
            "km" => Some(1000.0),
            "in" | "inch" => Some(0.0254),
            "ft" => Some(0.3048),
            "mi" | "mile" | "miles" => Some(1609.344),
            _ => None,
        }
    };
    if let (Some(a), Some(b)) = (len(from), len(to)) {
        return Some(val * a / b);
    }
    let mass = |u: &str| -> Option<f64> {
        match u {
            "g" => Some(1.0),
            "kg" => Some(1000.0),
            "oz" => Some(28.349523125),
            "lb" | "lbs" => Some(453.59237),
            _ => None,
        }
    };
    if let (Some(a), Some(b)) = (mass(from), mass(to)) {
        return Some(val * a / b);
    }
    let time = |u: &str| -> Option<f64> {
        match u {
            "ms" => Some(0.001),
            "s" | "sec" => Some(1.0),
            "min" | "m" => Some(60.0),
            "h" | "hr" | "hour" | "hours" => Some(3600.0),
            "d" | "day" | "days" => Some(86400.0),
            _ => None,
        }
    };
    if let (Some(a), Some(b)) = (time(from), time(to)) {
        return Some(val * a / b);
    }
    let norm_temp = |u: &str| match u {
        "c" | "°c" | "celsius" => Some('c'),
        "f" | "°f" | "fahrenheit" => Some('f'),
        "k" | "kelvin" => Some('k'),
        _ => None,
    };
    if let (Some(f), Some(t)) = (norm_temp(from), norm_temp(to)) {
        let c = match f {
            'c' => val,
            'f' => (val - 32.0) * 5.0 / 9.0,
            _ => val - 273.15,
        };
        return Some(match t {
            'c' => c,
            'f' => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates() {
        assert_eq!(calc("2+2*2"), Some(6.0));
        assert_eq!(calc("(1+2)^2^1"), Some(9.0));
        assert_eq!(calc("10 / 4"), Some(2.5));
        assert_eq!(calc("1,5*2"), Some(3.0));
        assert_eq!(calc("-3+1"), Some(-2.0));
        assert_eq!(calc("2024"), None, "a plain number is a search, not a sum");
        assert_eq!(calc("report-2024"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("(1+2"), None);
        assert_eq!(num(0.1 + 0.2), "0.3");
        assert_eq!(num(-0.0), "0");
    }

    #[test]
    fn rows() {
        let r = answers("2+2", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| x.3), Some("copy:4"));
        let k = answers("kill note", &[], || vec![(10, "notepad.exe".into()), (11, "chrome.exe".into())]);
        assert_eq!(k.len(), 1);
        assert_eq!(split(&k[0]).map(|x| x.3), Some("kill:10"));
        let m = answers("wifi", &[Mod::Command { name: "Restart Wi-Fi".into(), cmd: "x".into() }], Vec::new);
        assert!(m.is_empty(), "\"wifi\" is not in \"restart wi-fi\"");
        let m = answers("wi-fi", &[Mod::Command { name: "Restart Wi-Fi".into(), cmd: "x".into() }], Vec::new);
        assert_eq!(split(&m[0]).map(|x| x.3), Some("run:x"));
        assert!(answers("редактор реестра", &[], Vec::new).iter().any(|r| split(r).is_some_and(|x| x.3 == "run:regedit")));
        assert_eq!(split(r"C:\a.txt"), None);
    }

    #[test]
    fn a_mod_cannot_forge_the_action() {
        let r = row("Calc\u{1}x\u{1}y\u{1}run:evil", "s\u{1}", "g", "copy:a\nb\u{1}");
        assert_eq!(split(&r), Some(("Calcxyrun:evil", "s", "g", "copy:a\nb")));
    }

    #[test]
    fn two_ideograph_localized_tool_queries() {
        use winrust_common::Lang;
        let simplified = "\u{7ec8}\u{7aef}";
        let traditional = "\u{7d42}\u{7aef}";
        let actions = |q: &str, lang| {
            answers_for_language(q, &[], Vec::new, lang).into_iter()
                .filter_map(|r| split(&r).map(|(title, _, _, action)| (title.to_owned(), action.to_owned())))
                .collect::<Vec<_>>()
        };
        assert!(actions(simplified, Lang::Zh).contains(&(format!("Windows {simplified}"), "run:wt".into())));
        assert!(actions(traditional, Lang::ZhTw).contains(&(format!("Windows {traditional}\u{6a5f}"), "run:wt".into())));
        let assert_top = |q: &str, lang, title: &str, action: &str| {
            assert_eq!(actions(q, lang).first(), Some(&(title.to_owned(), action.to_owned())), "query {q:?}");
        };
        assert_top("设置", Lang::Zh, "Windows 设置", "run:ms-settings:");
        assert_top("設定", Lang::ZhTw, "Windows 設定", "run:ms-settings:");
        assert_top("语言", Lang::Zh, "语言和区域", "run:ms-settings:regionlanguage");
        assert_top("語言", Lang::ZhTw, "語言與地區", "run:ms-settings:regionlanguage");
        assert_top("时区", Lang::Zh, "日期和时间、时区", "run:ms-settings:dateandtime");
        assert_top("時區", Lang::ZhTw, "日期與時間、時區", "run:ms-settings:dateandtime");
        assert_top("服务", Lang::Zh, "服务", "run:services.msc");
        assert_top("言語", Lang::Ja, "言語と地域", "run:ms-settings:regionlanguage");
        assert_top("電卓", Lang::Ja, "電卓", "run:calc");
        assert_top("time zone", Lang::En, "Date and time, time zone", "run:ms-settings:dateandtime");
        assert!(actions(simplified, Lang::En).is_empty(), "match labels in the active locale only");
        assert!(actions("시각", Lang::En).is_empty(), "this is not a general short-query expansion");
        assert!(actions("Ter", Lang::Zh).iter().any(|(_, action)| action == "run:wt"));
        assert!(actions("te", Lang::En).is_empty(), "do not expand short Latin queries");
        assert!(actions("\u{7ec8}", Lang::Zh).is_empty(), "ignore one-character prefixes");
        assert!(actions("\u{7ec8}a", Lang::Zh).is_empty(), "do not expand mixed short queries");
        let cmd = Mod::Command { name: simplified.into(), cmd: "sample-mod".into() };
        assert!(!answers_for_language(simplified, &[cmd], Vec::new, Lang::Zh).iter()
            .any(|r| split(r).is_some_and(|(_, _, _, action)| action == "run:sample-mod")));
    }

    #[test]
    fn store() {
        let acts = |q: &str| answers(q, &[], Vec::new).iter().filter_map(|r| split(r).map(|x| x.3.to_string())).collect::<Vec<_>>();
        assert_eq!(acts("mods")[0], "store");
        assert_eq!(acts("магазин")[0], "store");
        assert!(!acts("modem").contains(&"store".to_string()), "only the whole word opens the store");
        assert_eq!(store_act("moddel:v:a.rhai"), Some((false, true, "a.rhai")));
        assert_eq!(store_act("run:x"), None);
    }

    #[test]
    fn converts_units_and_bases() {
        let r = answers("0xff", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| (x.0, x.3)), Some(("= 255 (0b11111111)", "copy:255")));
        let r = answers("0b101010", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| (x.0, x.3)), Some(("= 42 (0x2A)", "copy:42")));
        let r = answers("1024 mb to gb", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| (x.0, x.3)), Some(("= 1 GB", "copy:1")));
        let r = answers("0 c to f", &[], Vec::new);
        assert_eq!(split(&r[0]).map(|x| (x.0, x.3)), Some(("= 32 F", "copy:32")));
    }

    #[test]
    fn port_and_clipboard_rows() {
        let p = answers_with(
            "port 3000",
            &[],
            || vec![(4242, "node.exe".into())],
            || vec![PortEntry { proto: "TCP", port: 3000, pid: 4242 }],
            Vec::new,
        );
        assert_eq!(p.len(), 1);
        assert_eq!(split(&p[0]).map(|x| x.3), Some("kill:4242"));

        let c = answers_with(
            "cb foo",
            &[],
            Vec::new,
            Vec::new,
            || vec!["hello\nworld".into(), "foo bar".into()],
        );
        assert_eq!(c.len(), 1);
        assert_eq!(split(&c[0]).map(|x| (x.0, x.3)), Some(("foo bar", "copy:foo bar")));
    }
}
