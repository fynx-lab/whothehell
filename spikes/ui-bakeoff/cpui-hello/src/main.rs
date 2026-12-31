//! UI 栈对比用最小程序：一个标题 + 按钮计数 + 输入框 + 进度条
//! （与 slint-hello 功能等价，用于量 exe 体积 / 冷启动到窗口 / 空闲 RSS）
use cpui::{App, Options, Ui};

#[derive(Default)]
struct WhothehellProbe {
    count: u32,
    name: String,
}

impl App for WhothehellProbe {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(24).gap(12).children(|ui| {
            ui.heading(format_args!("Whothehell UI bakeoff — clicked {} times", self.count));
            if ui.button("Click").primary().clicked() {
                self.count += 1;
            }
            ui.text_input(&mut self.name).placeholder("输入点什么（测中文输入法）");
            ui.progress((f64::from(self.count) / 10.0).min(1.0)).w(200);
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    cpui::run(Options::default(), WhothehellProbe::default())
}
