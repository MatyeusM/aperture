# Local patches

## winit (Wayland drag-and-drop backport)

`patches/winit` is winit 0.30.13 vendored from
[FairyHmm/winit](https://github.com/FairyHmm/winit) commit
`96547a07cb946e19b1ad56007dafa0a890f38cf2`
("feat(wayland): add file drag-and-drop", based on 0.30.13),
wired in via `[patch.crates-io]` in the workspace root. It adds
incoming file drops and outgoing `winit::start_drag_files` on
native Wayland (see emilk/egui#8805 for the original patch).

Drop this patch (and this directory) when eframe moves to
winit 0.31, which ships drag-and-drop upstream.
