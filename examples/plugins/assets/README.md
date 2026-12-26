# Free Assets

Adds the window **Get Assets** to the editor, which finds assets in free online libraries,
in 2D and 3D projects of any language. None of them needs an account.

| Library | What it has | Licenses |
| --- | --- | --- |
| [OpenGameArt](https://opengameart.org) | 2D art, textures, 3D models, sounds, music | Differ. Shown for each asset. |
| [ambientCG](https://ambientcg.com) | Materials, textures, skies | CC0 |
| [Poly Haven](https://polyhaven.com) | Skies, materials, textures, 3D models | CC0 |
| [Openverse](https://openverse.org) | Sounds and music of Freesound, Jamendo and others | Differ. Shown for each asset. |
| [Fontsource](https://fontsource.org) | Fonts | Open source licenses, mostly OFL |

## Install

In the editor, open **Plugins…** in the menu at the top left, click
**Install a file…** and choose `assets.neoplugin`. In a terminal, inside the project's
folder:

```sh
neolove plugin add assets.neoplugin
```

It replaces the older plugin `ambientcg`. Materials that you got with that one stay
where they are, and count as downloaded.

## Use

Open **Get Assets** in the **Tools** menu, or click the cloud in the Project panel. The page *Get assets* of the manual
says more. Files go in `assets/<type>/<library>/<asset>`, with a `SOURCE.txt` that has
the author, the license and the credit to give. `assets/CREDITS.txt` lists all of them.

## How it is made

`window.luau` draws the window with the module `panel`. The other scripts are the
libraries. The page *Plugins* of the manual describes both. Other plugins can add
libraries, which then are in this window too.

## Notes on the sites

The plugin asks a site only for what you look at: a page of results when you search or
scroll, and one asset when you open or download it. Answers are kept for a while.

- **OpenGameArt** has no way for programs to search it, so the plugin reads its pages.
  If the site changes them, the plugin says that it can't read them, and needs an update.
- **Poly Haven** lets programs use its [API](https://polyhaven.com/our-api) under terms
  that are stricter for commercial products than those of its assets.
- **Kenney** asks programs in its `robots.txt` not to read its asset pages, so it is not
  here. Many of its packs are also on OpenGameArt: search for `kenney` there, or get them
  at [kenney.nl](https://kenney.nl/assets).

## Make the package

From the folder of a project that has this folder in `plugins/assets`:

```sh
neolove plugin pack assets
```
