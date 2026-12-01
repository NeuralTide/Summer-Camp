use gpui::{prelude::*,div,Context,Window,App,Application,WindowOptions,Bounds,WindowBounds,px,size};
use camp_ui::{button::{Button,Variant},card::card,controls::Meter,markdown::markdown,input::TextInput,icon::{icon,Icon}};
use camp_ui::style::css;
struct Gallery{input:gpui::Entity<TextInput>}
impl gpui::Render for Gallery{fn render(&mut self,_:&mut Window,_:&mut Context<Self>)->impl IntoElement{
    div().id("gallery").size_full().overflow_y_scroll().p(css(28.0)).flex().flex_col().gap(css(18.0)).bg(camp_ui::style::color(camp_theme::color::PAPER))
        .child(card().child(markdown("# Summer Camp component gallery\n\nNative fonts, controls, icons and math.")))
        .child(div().flex().gap(css(12.0)).children([Variant::Default,Variant::Primary,Variant::Correct,Variant::Wrong,Variant::Ghost].into_iter().enumerate().map(|(i,v)|Button::new(("variant",i),format!("{v:?}")).variant(v))))
        .child(card().child(Meter::new("meter",65.0,100.0)).child(self.input.clone()))
        .child(div().flex().flex_wrap().gap(css(18.0)).children(Icon::ALL.iter().map(|i|icon(*i,24.0))))
        .child(card().child(markdown("## Rich text and formulas\n\nA paragraph with **emphasis** and `inline code`.\n\n- One\n- Two\n\n$$\\frac{1}{2}+\\frac{1}{3}=\\frac{5}{6}$$")))
}}
pub fn run(){Application::new().with_assets(camp_ui::Assets).run(|cx:&mut App|{camp_ui::init(cx);let bounds=Bounds::centered(None,size(px(1440.0),px(960.0)),cx);cx.open_window(WindowOptions{window_bounds:Some(WindowBounds::Windowed(bounds)),..Default::default()},|_,cx|cx.new(|cx|Gallery{input:cx.new(|cx|TextInput::new(cx).placeholder("Type here"))})).expect("gallery window");cx.activate(true);});}
