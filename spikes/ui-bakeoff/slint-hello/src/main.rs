//! UI 栈对比用最小程序（与 cpui-hello 功能等价）
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let app = AppWindow::new()?;
    app.run()
}
