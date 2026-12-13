fn main() {
    println!("cargo:rerun-if-changed=assets/clew.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/clew.ico");
        res.set("ProductName", "clew (실타래)");
        res.set("FileDescription", "clew 하네스 제어판");
        if let Err(err) = res.compile() {
            panic!("Windows 아이콘 리소스 컴파일 실패: {err}");
        }
    }
}
