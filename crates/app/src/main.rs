// SPDX-License-Identifier: GPL-3.0-only
//! Desktop entry point, used for development with arrow keys, Enter and
//! Escape. `flexwormhole FILE...` and `flexwormhole --text TEXT` act like
//! sharing files or text from another app on Android.

use flexwormhole::platform::{Shared, simulate_share};

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {}
        [flag, text] if flag == "--text" => simulate_share(Shared::Text(text.clone())),
        [flag, link] if flag == "--open" => simulate_share(Shared::Code(link.clone())),
        files => simulate_share(Shared::Files {
            files: files.iter().map(Into::into).collect(),
            error: None,
        }),
    }
    flexwormhole::run()
}
