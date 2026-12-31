//! UI 栈对比用最小程序（gpui 版）：一个卡片里放标题 + 两个色块 + 一行说明
//! 目的只是量 exe 体积 / 冷启动到窗口 / 空闲 RSS，所以不引 gpui 的示例字体加载。
use gpui::{
    App, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

struct WhothehellProbe {
    count: usize,
}

impl Render for WhothehellProbe {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .bg(rgb(0x1f1f23))
            .size_full()
            .text_color(rgb(0xffffff))
            .child(format!("Whothehell UI bakeoff — gpui — clicked {} times", self.count))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().size_8().bg(gpui::red()).rounded_md())
                    .child(div().size_8().bg(gpui::green()).rounded_md())
                    .child(div().size_8().bg(gpui::blue()).rounded_md()),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(640.0), px(360.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| WhothehellProbe { count: 0 }),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
