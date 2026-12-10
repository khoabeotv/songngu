//! Hành vi bộ gõ ở mức phím: chữ đưa vào app, thay chữ trước con trỏ (API thay chữ hoặc xoá lùi).

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use songngu::context::Context;
use songngu::engine::{Config, Engine};
use songngu::ime::{AppKind, Event, Session};
use songngu::lexicon::{EnLex, VnLex};

fn lex() -> &'static (VnLex, EnLex) {
    static L: OnceLock<(VnLex, EnLex)> = OnceLock::new();
    L.get_or_init(|| songngu::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data")).unwrap())
}

fn session() -> Session<'static> {
    let (vn, en) = lex();
    Session::new(Engine::new(vn, en, Config::default()))
}

/// Đường xoá lùi (terminal, app chặn phím): không đọc chữ trong app.
fn blind() -> Session<'static> {
    let mut s = session();
    s.blind = true;
    s
}

/// Lật bằng Esc thay cho Backspace (tuỳ chọn "esc_flip").
fn esc(mut s: Session<'static>) -> Session<'static> {
    s.backspace_flip = false;
    s
}

/// Ngữ cảnh nhỏ: "xin visa" hay gặp, nhưng "may" chỉ đi sau "vía". Câu đệm để "may" không phổ biến quá mức.
fn ctx() -> &'static Context {
    static C: OnceLock<Context> = OnceLock::new();
    C.get_or_init(|| {
        let (vn, en) = lex();
        let text = "làm visa rồi\n".repeat(30)
            + &"anh xin visa\n".repeat(2)
            + &"cầu vía may mắn\n".repeat(20)
            + &"hôm nay trời đẹp quá đi chơi thôi\n".repeat(30)
            + &"please check the deploy log before the review today\n".repeat(30);
        Context::train(&text, vn, en)
    })
}

/// Giả lập app có ô nhập, áp `Action` như lớp OS: đường thay chữ dùng API thay chữ của app, đường xoá lùi bắn
/// Backspace (luôn có tác dụng).
#[derive(Default)]
struct App {
    doc: String,
    passed: Vec<char>,
    /// App không cho đọc chữ (cũng không cho thay).
    opaque: bool,
    /// App cho đọc nhưng bỏ qua vùng thay (chèn vào cuối).
    ignores_replace: bool,
    /// Số lần phải xoá chữ trong app.
    erases: usize,
    /// Chữ đọc được chỉ làm mới khi số ký tự đổi (VS Code: thay "i" bằng "í" thì vẫn đọc ra "i").
    lags: bool,
    seen: Option<String>,
}

impl App {
    /// `<` Backspace, `~` Esc, `^` Shift+Esc, `|` phím khác (Enter, click…).
    fn run(&mut self, s: &mut Session, keys: &str) -> &mut Self {
        for c in keys.chars() {
            let ev = match c {
                '<' => Event::Backspace,
                '~' => Event::Escape,
                '^' => Event::Flip,
                '|' => Event::Other,
                c => Event::Char(c),
            };
            if !self.lags || self.seen.as_ref().is_none_or(|v| v.chars().count() != self.doc.chars().count()) {
                self.seen = Some(self.doc.clone());
            }
            let before = (!self.opaque && !s.blind).then(|| self.seen.clone().unwrap());
            let a = s.handle(ev, before.as_deref());
            if a.erase > 0 {
                self.erases += 1;
            }
            if s.blind || !self.ignores_replace {
                for _ in 0..a.erase {
                    self.doc.pop();
                }
            }
            self.doc += &a.commit;
            if a.pass {
                self.passed.push(c);
                if c == '<' {
                    self.doc.pop();
                }
            }
        }
        self
    }
}

#[test]
fn typing_rewrites_the_word_in_place() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "truowfng deploy tas");
        assert_eq!(app.doc, "trường deploy tá");
        app.run(&mut s, "k ");
        assert_eq!(app.doc, "trường deploy task ");
        assert!(s.stats.rewrites > 0);
        assert!(app.erases > 0);
    }
}

#[test]
fn backspace_goes_to_the_app_when_only_the_last_letter_goes() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "tieengs<");
        assert_eq!(app.doc, "tiến");
        assert_eq!(app.passed, vec!['<']);
        app.run(&mut s, "g ");
        assert_eq!(app.doc, "tiếng ");
    }
}

#[test]
fn backspace_keeps_the_tone_and_the_engine_in_step() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        assert_eq!(app.run(&mut s, "tieengs<<<").doc, "ti");
        let mut app = App::default();
        assert_eq!(app.run(&mut s, " merges<").doc, " merge");
    }
}

#[test]
fn backspace_after_a_word_goes_to_the_app() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "truowfng <");
        assert_eq!(app.doc, "trường");
    }
}

#[test]
fn shift_escape_flips_the_current_and_the_last_word() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "khoong^");
        assert_eq!(app.doc, "khoong");
        app.run(&mut s, " truowfng ^");
        assert_eq!(app.doc, "khoong truowfng ");
        app.run(&mut s, "^");
        assert_eq!(app.doc, "khoong trường ");
    }
}

#[test]
fn escape_flips_what_was_just_typed_even_when_sure() {
    for mut s in [esc(session()), esc(blind())] {
        let mut app = App::default();
        app.run(&mut s, "truowfng ~");
        assert_eq!(app.doc, "truowfng ");
        s.esc_undo_window = Duration::ZERO;
        app.run(&mut s, "khoong~");
        assert_eq!(app.doc, "truowfng khoong");
        assert!(app.passed.is_empty());
    }
}

#[test]
fn escape_with_nothing_to_flip_belongs_to_the_app() {
    for mut s in [esc(session()), esc(blind()), session()] {
        let mut app = App::default();
        // không có phương án khác, hoặc đã qua phím khác (Enter): Esc của app
        app.run(&mut s, "ok~");
        app.run(&mut s, " truowfng|~");
        assert_eq!(app.doc, "ok trường");
        assert_eq!(app.passed, vec!['~', '|', '~']);
    }
}

#[test]
fn second_escape_right_after_a_flip_undoes_it_and_reaches_the_app() {
    for mut s in [esc(session()), esc(blind())] {
        let mut app = App::default();
        // không ngữ cảnh, "visa" sau "xin" hai bên sát nhau: Esc lật
        app.run(&mut s, "xin visa ~");
        assert_eq!(app.doc, "xin visa ");
        assert!(!s.eng.memory().is_empty());
        assert!(app.passed.is_empty());
        // Esc ngay sau đó: ý là Esc cho app -> trả lại chữ, quên điều vừa học, app nhận Esc
        app.run(&mut s, "~");
        assert_eq!(app.doc, "xin vía ");
        assert!(s.eng.memory().is_empty());
        assert_eq!(app.passed, vec!['~']);
    }
}

#[test]
fn escape_belongs_to_code_apps_but_shift_escape_still_flips() {
    for mut s in [session(), blind()] {
        s.app = AppKind::Code;
        let mut app = App::default();
        app.run(&mut s, "khoong~");
        assert_eq!(app.doc, "không");
        assert_eq!(app.passed, vec!['~']);
        let mut app = App::default();
        app.run(&mut s, "khoong^");
        assert_eq!(app.doc, "khoong");
    }
}

#[test]
fn escape_undoes_an_automatic_change_of_the_previous_word() {
    let (vn, en) = lex();
    let fresh = |blind: bool| {
        let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx()));
        s.blind = blind;
        s.backspace_flip = false;
        s.unsure_ratio = 1e30; // mọi từ có hai phương án đều tính là còn phân vân
        s
    };
    for blind in [false, true] {
        let mut s = fresh(blind);
        let mut app = App::default();
        app.run(&mut s, "xin visa may ");
        assert_eq!(app.doc, "xin vía may ", "blind {blind}: từ sau đổi từ trước");
        app.run(&mut s, "~");
        assert_eq!(app.doc, "xin visa may ", "blind {blind}: Esc hoàn tác");
        assert!(!s.eng.memory().is_empty());
        // đã gõ sang từ khác thì Esc không còn đụng lần tự đổi đó
        let mut s = fresh(blind);
        let mut app = App::default();
        app.run(&mut s, "xin visa may mawns ~");
        assert!(app.doc.starts_with("xin vía may "), "blind {blind}: {}", app.doc);
    }
}

#[test]
fn other_keys_end_the_word() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "xin vi|");
        assert_eq!(app.doc, "xin vi");
        assert_eq!(app.passed, vec!['|']);
    }
    // xoá lùi không đọc được chữ: sau phím đó (con trỏ có thể đã đi) không đụng chữ trước nữa
    let mut s = blind();
    let mut app = App::default();
    app.run(&mut s, "xin vi|s");
    assert_eq!(app.doc, "xin vis");
}

#[test]
fn excluded_apps_get_raw_keys() {
    let mut s = session();
    s.app = AppKind::Excluded;
    let mut app = App::default();
    app.run(&mut s, "truowfng");
    assert_eq!(app.passed.len(), 8);
}

#[test]
fn flipping_a_word_back_and_forth_leaves_only_the_final_choice() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "xin visa ^");
        assert!(!s.eng.memory().is_empty());
        // lật ngược lại: về lựa chọn ban đầu của bộ gõ, không còn gì để nhớ
        app.run(&mut s, "^");
        assert!(s.eng.memory().is_empty());
        app.run(&mut s, "^^^");
        let once = s.eng.memory().save();
        let mut s2 = session();
        App::default().run(&mut s2, "xin visa ^");
        assert_eq!(once, s2.eng.memory().save());
    }
}

#[test]
fn forget_clears_what_was_learned() {
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "truowfng ^");
    assert!(!s.eng.memory().is_empty());
    s.forget();
    assert!(s.eng.memory().is_empty());
}

#[test]
fn backspace_right_after_a_doubtful_word_flips_it() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        // "visa" sau "xin", không ngữ cảnh: hai phương án sát nhau
        app.run(&mut s, "xin visa <");
        assert_eq!(app.doc, "xin visa ");
        assert!(app.passed.is_empty());
        assert!(!s.eng.memory().is_empty());
        // Esc trơn là của app
        app.run(&mut s, "~");
        assert_eq!(app.passed, vec!['~']);
    }
}

#[test]
fn second_backspace_right_after_a_flip_gives_it_back_and_deletes() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        // giữ Backspace để xoá: chữ không bị lật, chỉ bị xoá
        app.run(&mut s, "xin visa <<<");
        assert_eq!(app.doc, "xin ví");
        assert!(s.eng.memory().is_empty());
    }
}

#[test]
fn backspace_flips_a_real_word_pair_even_when_the_context_is_sure() {
    let (vn, en) = lex();
    for blind in [false, true] {
        let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx()));
        s.blind = blind;
        let mut app = App::default();
        // corpus luôn "làm visa": ngữ cảnh rất chắc, nhưng "vía" vẫn là từ có thật
        app.run(&mut s, "lafm visa <");
        assert_eq!(app.doc, "làm vía ");
    }
}

/// Cần mô hình thật (`models/model.bin`, build tự tải); không có thì bỏ qua.
#[test]
fn next_word_does_not_flip_a_common_word_into_a_rare_one() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("models/model.bin");
    let Ok((vn, en, ctx)) = songngu::open_model(&path) else {
        eprintln!("bỏ qua: không có {}", path.display());
        return;
    };
    let (vn, en, ctx): (&'static _, &'static _, &'static _) = (Box::leak(Box::new(vn)), Box::leak(Box::new(en)), Box::leak(Box::new(ctx)));
    let typed = |min: f64| {
        let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx));
        s.lookahead_min_followers = min;
        let mut app = App::default();
        app.run(&mut s, "the deploy log nene model ");
        app.doc
    };
    // "nene" (nên gõ mũ muộn) cũng là từ Anh hiếm, gần như không có trong corpus; "nên" thì gặp rất nhiều
    assert_eq!(typed(0.0), "the deploy log nene model ", "không còn tái hiện lỗi cũ: sửa lại câu thử");
    assert_eq!(typed(100.0), "the deploy log nên model ");
}

#[test]
fn holding_backspace_flips_at_most_once() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "xin visa, ");
        let shown = app.doc["xin ".len()..app.doc.len() - 2].to_string();
        let mut seen = Vec::new();
        for _ in 0..3 {
            app.run(&mut s, "<");
            seen.push(app.doc.clone());
        }
        // lật, trả lại + xoá dấu cách, xoá dấu phẩy: không lật lại lần nào nữa
        assert_eq!(seen[1], format!("xin {shown},"));
        assert_eq!(seen[2], format!("xin {shown}"));
        assert!(s.eng.memory().is_empty());
    }
}

#[test]
fn backspace_deletes_after_a_sure_word() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        // "tiêng"/"tieeng": chỉ một phương án đáng kể, Backspace xoá dấu cách để gõ tiếp dấu
        app.run(&mut s, "tieeng <");
        assert_eq!(app.doc, "tiêng");
        assert_eq!(app.passed, vec!['<']);
    }
}

fn other_of_visa(w: &str) -> &'static str {
    if w == "visa" {
        "vía"
    } else {
        "visa"
    }
}

#[test]
fn deleting_a_doubtful_word_and_typing_it_again_gives_the_other_one() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "xin visa");
        let shown = app.doc["xin ".len()..].to_string();
        // đang gõ dở: xoá hết rồi gõ lại đúng các phím đó
        app.run(&mut s, &"<".repeat(shown.chars().count()));
        assert_eq!(app.doc, "xin ");
        app.run(&mut s, "visa");
        assert_eq!(app.doc, format!("xin {}", other_of_visa(&shown)));
    }
    // gõ tiếp khác đi thì thôi: như chưa từng xoá
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "xin visa");
    let n = app.doc["xin ".len()..].chars().count();
    app.run(&mut s, &"<".repeat(n));
    app.run(&mut s, "visas");
    let mut fresh = App::default();
    fresh.run(&mut session(), "xin visas");
    assert_eq!(app.doc, fresh.doc);
}

#[test]
fn deleting_a_finished_doubtful_word_and_typing_it_again_gives_the_other_one() {
    for mut s in [esc(session()), esc(blind())] {
        let mut app = App::default();
        app.run(&mut s, "xin visa ");
        let shown = app.doc["xin ".len()..app.doc.len() - 1].to_string();
        app.run(&mut s, &"<".repeat(shown.chars().count() + 1));
        assert_eq!(app.doc, "xin ");
        app.run(&mut s, "visa ");
        assert_eq!(app.doc, format!("xin {} ", other_of_visa(&shown)));
        assert!(!s.eng.memory().is_empty());
    }
}

#[test]
fn a_word_the_user_flipped_stays_flipped_when_the_message_is_sent() {
    // Ngữ cảnh "xin visa": engine chọn "visa", người dùng lật sang "vía" (gõ lại từ vừa xoá, Shift+Esc, Backspace sau
    // dấu cách). Enter, ? ngay sau từ, dấu cách rồi Enter hay từ sau không được đổi lại thành "visa" (khả năng hết câu,
    // từ sau). Lỗi cũ: "trộm dias", xoá rồi gõ lại ra "día", Enter gửi đi "trộm dias".
    let (vn, en) = lex();
    for mode in ["replace", "blind", "opaque"] {
        let fresh = || {
            let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx()));
            s.blind = mode == "blind";
            (s, App { opaque: mode == "opaque", ..Default::default() })
        };
        let (mut s, mut app) = fresh();
        assert_eq!(app.run(&mut s, "xin visa|").doc, "xin visa", "{mode}: engine tự chọn visa");
        for (flip, flipped) in [
            ("xin visa<<<<visa", "xin vía"),
            ("xin visa^", "xin vía"),
            // từ đã chốt: Backspace lật, Backspace ngay sau trả lại và xoá dấu cách, xoá nốt từ rồi gõ lại
            ("xin visa <<<<<<visa", "xin vía"),
            ("xin visa <", "xin vía "),
        ] {
            let (mut s, mut app) = fresh();
            assert_eq!(app.run(&mut s, flip).doc, flipped, "{mode}: {flip}");
            for end in ["|", "?", " |", ", ", " roofi "] {
                let (mut s, mut app) = fresh();
                let keys = format!("{flip}{end}");
                let want = format!("{flipped}{}", end.replace('|', "").replace("roofi", "rồi"));
                assert_eq!(app.run(&mut s, &keys).doc, want, "{mode}: {keys}");
            }
        }
        // gõ lại sau khi xoá hết từ đã chốt: nhớ "vía" sau "xin", không phải sau từ đã xoá
        let (mut s, mut app) = fresh();
        app.run(&mut s, "xin visa <<<<<<visa ");
        let saved = s.eng.memory().save();
        assert!(saved.contains("pair\txin\tvia1\t1\n") && !saved.contains("pair\tvisa\t"), "{mode}: {saved}");
    }
    // đúng câu đã báo, với mô hình thật (không có thì bỏ qua)
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("models/model.bin");
    let Ok((vn, en, ctx)) = songngu::open_model(&path) else { return };
    for mode in ["replace", "blind", "opaque"] {
        let mut s = Session::new(Engine::new(&vn, &en, Config::default()).with_context(&ctx));
        s.blind = mode == "blind";
        let mut app = App { opaque: mode == "opaque", ..Default::default() };
        assert_eq!(app.run(&mut s, "troojm dias<<<<dias|").doc, "trộm día", "{mode}");
    }
}

#[test]
fn retyping_a_sure_word_keeps_it() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "khoong<<<<<khoong ");
        assert_eq!(app.doc, "không ");
    }
}

// ---- đường thay chữ: đọc chữ trong app ----

#[test]
fn cursor_moved_by_a_click_starts_a_new_word_without_touching_old_text() {
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "xin tie");
    // người dùng click về đầu dòng (bộ gõ không được báo): chữ trước con trỏ giờ khác hẳn
    let rest = std::mem::take(&mut app.doc);
    app.run(&mut s, "ees");
    assert_eq!(app.doc, "ế");
    assert_eq!(rest, "xin tie");
}

#[test]
fn one_cursor_move_is_not_a_lagging_app() {
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "xin tie");
    app.doc.clear();
    app.run(&mut s, "ees khoong");
    assert!(!s.blind);
    assert_eq!(app.doc, "ế không");
}

#[test]
fn deleting_the_space_after_a_word_lets_typing_continue_into_it() {
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "xin chao tieeng <s ");
        assert!(app.doc.ends_with(" tiếng "), "{}", app.doc);
    }
    // ô không cho đọc chữ (Zalo, vài app Flutter): nhớ từ vừa gõ
    let mut s = session();
    let mut app = App { opaque: true, ..Default::default() };
    app.run(&mut s, "xin chao tieeng <s ");
    assert!(app.doc.ends_with(" tiếng "), "{}", app.doc);
    // chưa xoá hết dấu ngăn cách: từ mới
    let mut s = blind();
    let mut app = App::default();
    app.run(&mut s, "tieeng, <s");
    assert_eq!(app.doc, "tiêng,s");
}

#[test]
fn typing_right_after_a_word_reopens_it() {
    let mut s = session();
    let mut app = App { doc: "xin chào tiêng".into(), ..Default::default() };
    // con trỏ dính vào "tiêng" (quên dấu): gõ s thêm dấu cho chính từ đó
    app.run(&mut s, "s ");
    assert_eq!(app.doc, "xin chào tiếng ");
}

#[test]
fn escape_fixes_an_earlier_word_after_the_cursor_goes_back_behind_it() {
    let mut s = esc(session());
    let mut app = App::default();
    app.run(&mut s, "xin visa may mawns ");
    assert_eq!(app.doc, "xin vía may mắn ");
    // click vào ngay sau "vía" (phần sau con trỏ không liên quan)
    app.doc.truncate("xin vía".len());
    s.esc_undo_window = Duration::ZERO; // bấm lại sau một lúc: lật lại chứ không chuyển Esc cho app
    app.run(&mut s, "|~");
    assert_eq!(app.doc, "xin visa");
    app.run(&mut s, "~");
    assert_eq!(app.doc, "xin vía");
    assert!(!s.eng.memory().is_empty());
}

#[test]
fn escape_leaves_text_typed_elsewhere_alone_but_shift_escape_flips_it() {
    let mut s = esc(session());
    let mut app = App { doc: "hôm nay tét".into(), ..Default::default() };
    app.run(&mut s, "~");
    assert_eq!(app.doc, "hôm nay tét");
    assert_eq!(app.passed, vec!['~']);
    // không biết phím đã gõ: đặt phím dấu thanh ở chỗ cho ra từ Anh có thật (te-s-t, không phải tets)
    app.run(&mut s, "^");
    assert_eq!(app.doc, "hôm nay test");
    let mut app = App { doc: "xin visa ".into(), ..Default::default() };
    app.run(&mut s, "^");
    assert_eq!(app.doc, "xin vía ");
}

// ---- app không thay chữ được: chuyển sang xoá lùi ----

#[test]
fn app_that_ignores_replacement_switches_to_backspace() {
    let mut s = session();
    let mut app = App { ignores_replace: true, ..Default::default() };
    // "ta" -> "tá" là lần thay đầu tiên; app chèn vào cuối thành "taá", phím sau phát hiện
    app.run(&mut s, "tas");
    app.run(&mut s, "k");
    assert!(s.blind);
    assert_eq!(s.take_direct_broke(), Some(songngu::ime::REASON_IGNORED));
    app.run(&mut s, " truowfng duodwcj ");
    assert!(app.doc.ends_with(" trường được "), "{}", app.doc);
}

#[test]
fn app_that_hides_its_text_still_gets_rewrites_by_position() {
    // Zalo, vài app Flutter: không cho đọc chữ nhưng thay theo vị trí con trỏ được
    let mut s = session();
    let mut app = App { opaque: true, ..Default::default() };
    app.run(&mut s, "truowfng tas");
    assert_eq!(app.doc, "trường tá");
    app.run(&mut s, "k ddi duodwcj ");
    assert_eq!(app.doc, "trường task đi được ");
    assert!(!s.blind);
    assert!(s.take_direct_broke().is_none());
}

#[test]
fn text_changed_by_the_system_right_after_a_rewrite_is_not_a_broken_app() {
    // macOS tự viết hoa đầu câu / tự sửa chính tả đúng lúc bộ gõ vừa thay chữ: chữ trước con trỏ khác chữ bộ gõ để
    // lại, nhưng app vẫn thay chữ đúng. Chỉ khác chữ hoa thì không tính; khác hẳn thì phải 3 lần thay liền mới chuyển.
    let mut s = session();
    let mut app = App::default();
    for _ in 0..5 {
        app.run(&mut s, "tas");
        app.doc = app.doc.replace("tá", "Tá");
        app.run(&mut s, " ");
    }
    assert!(s.take_direct_broke().is_none() && !s.blind);
    for i in 1..=3 {
        app.run(&mut s, "tas");
        app.doc = app.doc.replace("tá", "to");
        app.run(&mut s, " ");
        let broke = s.take_direct_broke();
        assert_eq!(broke.is_some(), i == 3, "lần {i}: {broke:?}");
    }
    assert_eq!(s.take_direct_broke(), None);
    // một lần thay đúng xen giữa thì đếm lại từ đầu
    let mut s = session();
    let mut app = App::default();
    for _ in 0..4 {
        app.run(&mut s, "tas");
        app.doc = app.doc.replace("tá", "to");
        app.run(&mut s, " tas ");
    }
    assert!(s.take_direct_broke().is_none() && !s.blind, "{}", app.doc);
}

#[test]
fn context_lost_by_a_click_comes_back_from_the_text_before_the_cursor() {
    // Gõ tiếng Anh ở một ô, "|" (click/đổi app) sang ô khác đã có "cầu ": từ sau đọc lại ngữ cảnh từ chữ trước con trỏ
    // ("cầu vía" hay gặp), không đoán theo tiếng Anh vừa gõ ở ô cũ.
    let (vn, en) = lex();
    let run = |resume: bool, other: &str| {
        let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx()));
        s.resume_context = resume;
        let mut app = App::default();
        app.run(&mut s, "please check the deploy log |");
        app.doc = other.into();
        app.run(&mut s, "visa ");
        app.doc.clone()
    };
    assert_eq!(run(true, "cầu "), "cầu vía ");
    assert_eq!(run(false, "cầu "), "cầu visa ");
    // hết câu trước con trỏ: từ sau vẫn là đầu câu
    assert_eq!(run(true, "please check the log. "), "please check the log. visa ");
}

#[test]
fn a_late_hat_habit_is_learned_and_changes_the_close_calls() {
    // "theme" thường là từ Anh. Người quen gõ mũ muộn (thêm = t-h-e-m-e) thì sau một thời gian ra "thêm".
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "theme ");
    assert_eq!(app.doc, "theme ");
    for _ in 0..150 {
        app.run(&mut s, "cana tieen ");
    }
    // từ cuối còn lật được nên chưa tính
    let saved = s.eng.memory().save();
    assert!(saved.contains("habit\tlate\t299\t150\n"), "{saved}");
    let mut app = App::default();
    app.run(&mut s, "theme ");
    assert_eq!(app.doc, "thêm ");
    // tắt học thói quen: về mức phạt chung
    s.eng.cfg.adapt = false;
    let mut app = App::default();
    app.run(&mut s, "theme ");
    assert_eq!(app.doc, "theme ");
}

#[test]
fn two_swapped_keys_still_give_the_vietnamese_word() {
    // nyaf -> này, ddwang -> đăng: phím đảo không thành âm tiết thì thử đảo lại hai phím liền nhau, chốt ở dấu cách
    for mut s in [session(), blind()] {
        let mut app = App::default();
        app.run(&mut s, "nyaf ddwang nhaapj ");
        assert_eq!(app.doc, "này đăng nhập ");
    }
    // viết tắt toàn hoa gõ đúng như vậy
    let mut s = session();
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "CSO ").doc, "CSO ");
    // lật bỏ từ bộ gõ tự sửa: nhớ giữ "nyaf" ở đây, không trừ điểm "này" ở chỗ khác; lật lại thì quên hết
    let mut s = session();
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "nyaf ^").doc, "nyaf ");
    let saved = s.eng.memory().save();
    assert!(saved.contains("pair\t<s>\tnyaf\t1\n") && !saved.contains("nay2"), "{saved}");
    assert_eq!(app.run(&mut s, "^").doc, "này ");
    assert!(s.eng.memory().is_empty(), "{}", s.eng.memory().save());
}

#[test]
fn fw_stays_fw_at_any_word_end() {
    // báo lỗi: "fw" (firewall) thành "ừ" khi chốt bằng dấu cách, dấu câu hay Enter
    for mut s in [session(), blind()] {
        let mut app = App::default();
        assert_eq!(app.run(&mut s, "fw Fw, fw. fw|").doc, "fw Fw, fw. fw");
        let mut app = App::default();
        assert_eq!(app.run(&mut s, "uwf wf, uwmf|").doc, "ừ ừ, ừm");
    }
    // câu thật trong typing-log, với mô hình đầy đủ
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("models/model.bin");
    let Ok((vn, en, ctx)) = songngu::open_model(&path) else {
        eprintln!("bỏ qua: không có {}", path.display());
        return;
    };
    let mut s = Session::new(Engine::new(&vn, &en, Config::default()).with_context(&ctx));
    let mut app = App::default();
    app.run(&mut s, "bajn giao ddi conf fw owr openstack, khoong chawjn fw|");
    assert_eq!(app.doc, "bạn giao đi còn fw ở openstack, không chặn fw");
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "fw ").doc, "fw ");
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "uwf, conf wf thif sao|").doc, "ừ, còn ừ thì sao");
}

#[test]
fn the_last_word_of_a_message_prefers_the_option_that_ends_sentences() {
    // "as" gần như không bao giờ đứng cuối câu, "á" thì hay: Enter (hoặc ? !) ngay sau từ, hay sau dấu cách rồi Enter
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("models/model.bin");
    let Ok((vn, en, ctx)) = songngu::open_model(&path) else {
        eprintln!("bỏ qua: không có {}", path.display());
        return;
    };
    let (vn, en, ctx): (&'static _, &'static _, &'static _) = (Box::leak(Box::new(vn)), Box::leak(Box::new(en)), Box::leak(Box::new(ctx)));
    let typed = |keys: &str, ratio: f64| {
        let cfg = Config { commit_stick: 1.0, ..Config::default() };
        let mut s = Session::new(Engine::new(vn, en, cfg).with_context(ctx));
        s.end_ratio = ratio;
        let mut app = App::default();
        app.run(&mut s, keys);
        app.doc
    };
    assert_eq!(typed("nguwowfi quay as|", 0.0), "người quay as", "không còn tái hiện lỗi cũ: sửa lại câu thử");
    // lúc gõ đã hiện "á": bấm cách thì giữ, không đổi thành "as" vì chênh ít; trừ ở đầu câu
    let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx));
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "nguwowfi quay as ").doc, "người quay á ");
    // đầu dòng trong một ô toàn tiếng Anh (SQL): "as" là tiếng Anh, kể cả khi bộ gõ đọc lại ô sau khi click vào
    let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx));
    let mut app = App { doc: "select count(*)\nfrom orders o\n".into(), ..Default::default() };
    assert_eq!(app.run(&mut s, "as ").doc, "select count(*)\nfrom orders o\nas ");
    let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx));
    let mut app = App::default();
    assert_eq!(app.run(&mut s, "as ").doc, "as ");
    // vừa chat tiếng Việt ở app khác rồi click vào trình soạn SQL: tiếng gần đây lấy theo chữ trong ô, nên ngay lúc
    // gõ đã hiện "as", Enter cũng giữ "as"
    let sql = "ORDER BY\n    login_date DESC; ";
    for keys in ["as", "as|"] {
        let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx));
        let mut chat = App::default();
        chat.run(&mut s, "hoom nay minhf ddi awn trwa owr ddaau nhir, chieuf nay hopj luc ba giowf nhes|");
        let mut app = App { doc: sql.into(), ..Default::default() };
        app.run(&mut s, keys);
        assert_eq!(app.doc, format!("{sql}as"), "{keys}");
    }
    for (keys, want) in [
        ("nguwowfi quay as|", "người quay á"),
        ("nguwowfi quay as?", "người quay á?"),
        ("nguwowfi quay as |", "người quay á "),
        ("such as|", "such as"),
    ] {
        assert_eq!(typed(keys, 1.0), want, "{keys}");
    }
}

#[test]
fn teen_code_onsets_type_as_vietnamese_but_english_words_stay() {
    // zậy, zẻ, wỷ, kó, jì: corpus không có, ước theo vậy, vẻ, quỷ, có, gì
    let (vn, en) = lex();
    let mut s = Session::new(Engine::new(vn, en, Config::default()).with_context(ctx()));
    let mut app = App::default();
    app.run(&mut s, "sao zaajy, lafm zif zij? zui zer nhes ");
    assert_eq!(app.doc, "sao zậy, làm zì zị? zui zẻ nhé ");
    let mut app = App::default();
    app.run(&mut s, "con wyr nayf, ween roofi, wf, uwowcs gif wa ");
    assert_eq!(app.doc, "con wỷ này, wên rồi, ừ, ước gì ưa ");
    let mut app = App::default();
    app.run(&mut s, "anh kos ddi khoong, kuxng ddc, lafm jif dzaajy, kis teen ");
    assert_eq!(app.doc, "anh kó đi không, kũng đc, làm jì dzậy, kí tên ");
    let mut app = App::default();
    app.run(&mut s, "anh ddi zoom zero zips zone, what was wry, key kits jar jobs ");
    assert_eq!(app.doc, "anh đi zoom zero zips zone, what was wry, key kits jar jobs ");
}

#[test]
fn a_non_syllable_form_flipped_to_once_comes_back_by_itself() {
    // "ừk", "đzai" không phải âm tiết Việt: chỉ ra được bằng Ctrl/Shift+Esc. Đã lật một lần thì lần sau tự ra, và
    // trang Đã học hiện đúng chữ.
    let mut s = session();
    let mut app = App::default();
    app.run(&mut s, "uwfk ddzai ");
    assert_eq!(app.doc, "uwfk ddzai ");
    let mut app = App::default();
    app.run(&mut s, "uwfk^ ddzai^ ");
    assert_eq!(app.doc, "ừk đzai ");
    let mut app = App::default();
    app.run(&mut s, "uwfk ddzai uwfk ");
    assert_eq!(app.doc, "ừk đzai ừk ");
    assert_eq!(songngu::context::key_to_word(&songngu::context::canon("ừk")), "ừk");
}

#[test]
fn an_app_that_refreshes_its_text_late_keeps_the_word_and_the_flip() {
    // VS Code: thay "i" bằng "í" (cùng số ký tự) thì chữ đọc được chưa đổi tới khi con trỏ dời. Bộ gõ không được
    // tưởng con trỏ đã đi: "visa" không thành "vía", Shift+Esc vẫn lật từ đang gõ, app không bị chuyển sang chặn phím.
    let mut s = session();
    let mut app = App { lags: true, ..Default::default() };
    app.run(&mut s, "visa tas^");
    assert_eq!(app.doc, "visa tas");
    for _ in 0..5 {
        app.run(&mut s, " tieengs vieejt");
    }
    assert!(app.doc.ends_with(" tiếng việt"), "{}", app.doc);
    assert!(s.take_direct_broke().is_none() && !s.blind);
}

#[test]
fn typing_on_after_deleting_into_the_last_word_continues_that_word() {
    // Chặn phím, ô không cho đọc chữ: bộ gõ tự theo dõi phần chưa xoá của từ vừa gõ. "kibna " + 3 Backspace còn "kib"
    // ngay trước con trỏ, gõ "ana" là gõ tiếp vào nó ("kibana"), không phải từ mới "ana" -> "ân". Người gõ mũ muộn
    // ("phanaf" -> "phần") thì "ana" đứng riêng ra "ân".
    let (vn, en) = lex();
    let cfg = Config { late_penalty: 1.0, adapt: false, ..Config::default() };
    for mode in ["replace", "blind", "opaque"] {
        let mut s = Session::new(Engine::new(vn, en, cfg.clone()));
        s.blind = mode == "blind";
        let mut app = App { opaque: mode == "opaque", ..Default::default() };
        app.run(&mut s, "kibna <<<ana, havna, <<<<ana staus <<<tus nguoi <<wif ");
        assert_eq!(app.doc, "kibana, havana status người ", "{mode}");
        // phần còn lại là từ Việt cũng gõ tiếp được; từ Việt gõ mũ muộn vẫn ra như cũ
        app.run(&mut s, "tieengs <<<n ana bana phanaf ");
        assert_eq!(app.doc, "kibana, havana status người tiến ân bân phần ", "{mode}");
    }
}
