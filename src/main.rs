mod app;
mod applications;

use applications::Applications;

fn main() {
    app::run(Applications::load());
}
