//! Minimal GEDK inspection view for `labrador_ldpc_gedk`.

use gedk::prelude::*;

pub struct LabradorLdpcView {
    pub code_name: String,
    pub k_bits: usize,
    pub n_bits: usize,
    pub last_iters: usize,
}

impl Default for LabradorLdpcView {
    fn default() -> Self {
        Self {
            code_name: "TM8192".to_string(),
            k_bits: 4096,
            n_bits: 8192,
            last_iters: 0,
        }
    }
}

impl Render for LabradorLdpcView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().child(format!(
            "labrador-ldpc {} (k={}, n={}, iters={})",
            self.code_name, self.k_bits, self.n_bits, self.last_iters
        ))
    }
}
