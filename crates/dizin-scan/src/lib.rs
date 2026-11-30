//! Dosya sistemi tarama ve canlı izleme (spec §8 [1] Scan & Watch).
//!
//! - [`scan`]: kökü paralel yürür, her dosya için yalnızca `stat` alıp [`FileMeta`] üretir; içerik okunmaz.
//! - [`watch`]: `notify` + debounce ile değişiklikleri izler, tekilleştirilmiş mutlak yol listeleri verir.
//!
//! Tüm yollar NFC normalize edilir (macOS dosya adlarını NFD döndürebilir; spec §7, §12).
//! `.gitignore` / `.ignore` dosyaları bilinçli olarak dikkate alınmaz; kullanıcı dosyalarını yalnızca
//! `.dizinignore` (gitignore sözdizimi) ve buradaki varsayılan listeler gizler.

mod filter;
pub use filter::should_index_path;
mod scan;
mod watch;

pub use scan::{FileMeta, ScanOptions, ScanStats, scan};
pub use watch::{WatchHandle, watch};

/// Varsayılan olarak alt ağacına girilmeyen dizin adları (her derinlikte, ada göre tam eşleşme).
/// CLI/UI ayarlarda gösterir; `ScanOptions::extra_ignore_globs` içinde `!node_modules` gibi bir
/// beyaz liste kalıbıyla tek tek geri açılabilir.
pub const DEFAULT_IGNORE_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".svn",
    ".hg",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    "Library",
    "AppData",
    "$RECYCLE.BIN",
    "System Volume Information",
    ".Trash",
    ".Spotlight-V100",
    ".fseventsd",
    "dist",
    "build",
    ".next",
    ".gradle",
    ".idea",
    ".vscode",
    // Paket / bağımlılık klasörleri (kullanıcı isteği: node_modules gibi tüm paket klasörleri varsayılan hariç).
    // Gizli (nokta ile başlayan) klasörler zaten atlanır; burada yalnızca görünür adlar.
    "vendor",            // Composer (PHP), Go modules, Bundler (Ruby), Cargo vendor
    "bower_components",
    "jspm_packages",
    "web_modules",
    "elm-stuff",
    "site-packages",     // Python (venv dışındaki kurulumlar)
    "Pods",              // CocoaPods
    "Carthage",
    "DerivedData",       // Xcode derleme çıktısı
    "deps",              // Elixir/Mix
    "_build",            // Elixir/Mix, Sphinx
    "obj",               // .NET ara çıktı
    "dist-newstyle",     // Cabal
    "coverage",
    "htmlcov",
    "CMakeFiles",
    "cmake-build-debug",
    "cmake-build-release",
    "gems",              // Ruby (vendor/bundle dışı kurulumlar)
];

/// Varsayılan olarak atlanan dosya kalıpları (gitignore sözdizimi, büyük/küçük harf duyarsız).
/// Kullanıcının **düzenleyebildiği** hariç listesine (`Settings.extra_ignore_globs`) ilk açılışta tohumlanan kalıplar:
/// kaynak kod, stil, kabuk betiği, derleme artığı ve proje yapılandırması. Kullanıcı isteği (3 Eyl 2026): "*.js, *.php,
/// *.py gibi tüm kaynak kodlar varsayılan olarak eklenmesin; gerekirse kullanıcı satırı silsin." Sabit listelerden farkı:
/// Ayarlar'da görünür ve silinebilir. JSON/XML/CSV/HTML bilerek yok (e-Fatura XML, veri dosyaları, kaydedilmiş sayfalar).
pub const DEFAULT_USER_IGNORE_GLOBS: &[&str] = &[
    // JavaScript / TypeScript / web bileşenleri
    "*.js", "*.mjs", "*.cjs", "*.jsx", "*.ts", "*.tsx", "*.vue", "*.svelte", "*.astro", "*.map",
    // PHP / Python / Ruby
    "*.php", "*.phtml", "*.py", "*.pyi", "*.pyx", "*.rb", "*.erb", "*.rake",
    // Derlenen diller
    "*.go", "*.rs", "*.java", "*.kt", "*.kts", "*.scala", "*.groovy", "*.gradle",
    "*.swift", "*.m", "*.mm", "*.c", "*.h", "*.cc", "*.cpp", "*.cxx", "*.hpp", "*.hh", "*.cs", "*.fs", "*.vb",
    "*.dart", "*.lua", "*.pl", "*.pm", "*.r", "*.jl", "*.ex", "*.exs", "*.erl", "*.hs", "*.clj", "*.cljs", "*.elm",
    "*.ml", "*.mli", "*.nim", "*.zig", "*.sol",
    // Kabuk / betik
    "*.sh", "*.bash", "*.zsh", "*.fish", "*.ps1", "*.psm1", "*.bat", "*.cmd",
    // Stil / şablon / sorgu
    "*.css", "*.scss", "*.sass", "*.less", "*.styl", "*.twig", "*.hbs", "*.ejs", "*.pug", "*.jinja", "*.j2", "*.mustache",
    "*.sql", "*.graphql", "*.gql", "*.proto", "*.thrift",
    // Derleme artığı / ikili
    "*.so", "*.dylib", "*.dll", "*.a", "*.lib", "*.obj", "*.wasm",
    // Proje yapılandırması
    "*.yml", "*.yaml", "*.toml", "*.ini", "*.cfg", "*.conf", "*.properties", "*.log",
    "Makefile", "*.mk", "Dockerfile", "CMakeLists.txt", "*.cmake",
];

/// macOS paketleri (bundle): dışarıdan tek dosya gibi görünür, içinde binlerce dosya vardır. Dizin adı bu
/// soneklerden biriyle bitiyorsa alt ağacına girilmez (büyük/küçük harf duyarsız).
pub const DEFAULT_IGNORE_DIR_SUFFIXES: &[&str] = &[
    ".app", ".framework", ".bundle", ".kext", ".appex", ".plugin", ".dsym",
    ".xcodeproj", ".xcworkspace", ".playground",
    ".photoslibrary", ".musiclibrary", ".tvlibrary", ".aplibrary", ".imovielibrary",
];

/// Dizin adı varsayılan hariç listesinde mi ([`DEFAULT_IGNORE_DIRS`] tam ad veya [`DEFAULT_IGNORE_DIR_SUFFIXES`] sonek)?
pub fn is_ignored_dir_name(name: &str) -> bool {
    if DEFAULT_IGNORE_DIRS.contains(&name) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    DEFAULT_IGNORE_DIR_SUFFIXES.iter().any(|s| lower.ends_with(s))
}

pub const DEFAULT_IGNORE_FILES: &[&str] = &[
    "*.tmp",
    "*.part",
    "*.crdownload",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    "*.lock",
    "*.swp",
    "*.pyc",
    "*.o",
    "*.class",
];

/// Güvenlik (spec §14): hiçbir ayarla indekslenmeyen kalıplar. `extra_ignore_globs` veya `.dizinignore`
/// içindeki beyaz liste (`!`) kuralları bu listeyi geçersiz kılamaz.
pub const NEVER_INDEX_FILES: &[&str] = &[
    ".env",
    ".env.*",
    "id_rsa",
    "id_ed25519",
    "*.key",
    "*.pem",
    "*.p12",
    "*.pfx",
    "*.kdbx",
    "*.keychain",
    "*.keychain-db",
    // Faz 4 bulgusu: Downloads'ta bulut servis hesabı anahtarları indekslenmişti (spec §14 v0.3)
    "*firebase-adminsdk*.json",
    "*service-account*.json",
    "*service_account*.json",
    "*serviceaccount*.json",
    "gcp-key*.json",
    "*credentials*.json",
    "credentials",
    "*.p8",
    "*.jks",
    "*.keystore",
    ".netrc",
    ".npmrc",
    ".pypirc",
    "*.ovpn",
    ".htpasswd",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
];

/// Her dizinde aranan, gitignore sözdizimli hariç tutma dosyasının adı.
pub const IGNORE_FILE_NAME: &str = ".dizinignore";

/// [`watch`] için önerilen debounce süresi (spec §8: 500 ms).
pub const DEFAULT_DEBOUNCE_MS: u64 = 500;
