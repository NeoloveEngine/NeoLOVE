# HDR sky

Metal and plastic balls, from polished to rough, lit by nothing but an HDR
panorama. Its sun is thousands of times brighter than the sky, so the balls have
a sunny and a shaded side, and the metal ones reflect it as a sharp point or a
wide glow.

Run the example with `neolove run examples/hdr-sky`.

`assets/evening.hdr` was generated for this example. Replace it with any `.hdr`
or `.exr` panorama; the manual says
[where to get some](../../docs/manual/component-environment3d.md#hdr-skies).

To compare a renderer with the software reference frame:

```sh
neolove validate-3d examples/hdr-sky --backend vulkan --width 640 --height 360 --baseline examples/hdr-sky/baseline/software-640x360.png
```
