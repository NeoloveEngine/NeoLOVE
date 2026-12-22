# Night Signal

![Soft bloom over a moonlit lake](preview.png)

Run `cargo run -- run examples/bloom-2d` from the repository root. Press **B** for bloom and **V** for vignette. Both start enabled.

Open `cargo run -- editor examples/bloom-2d` and deselect all entities to edit the scene's **Post Process** settings. Try setting Bloom Radius to 8 for a tight halo, or raise Threshold to 0.9 to isolate only the brightest shapes. The artwork uses editable Shape2D components. The controller handles only the keyboard toggles and their labels.
