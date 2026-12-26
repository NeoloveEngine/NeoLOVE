<!-- page: get-assets | Get assets -->
# Get assets

The **Get Assets** window finds art, sounds, models and more in online libraries, and puts
them in your project. It comes with the [plugin](plugins.md) **Free Assets**, which is in
`examples/plugins/assets`. The plugin has these libraries:

| Library | What it has | Licenses |
| --- | --- | --- |
| [OpenGameArt](https://opengameart.org) | 2D art, textures, 3D models, sounds, music | Many. Each asset has its own. |
| [ambientCG](https://ambientcg.com) | Materials, textures, skies | CC0 |
| [Poly Haven](https://polyhaven.com) | Skies, materials, textures, 3D models | CC0 |
| [Openverse](https://openverse.org) | Sounds and music of Freesound, Jamendo and others | Many. Each asset has its own. |
| [Fontsource](https://fontsource.org) | Fonts | Open source licenses, mostly OFL |

None of them needs an account. Other plugins can add more.

## Install the plugin

Open **Plugins…** in the menu at the top left, click **Install a file…** and choose
`assets.neoplugin`. In a terminal, inside the project's folder:

```sh
neolove plugin add assets.neoplugin
```

## Find something and use it

1. Open **Get Assets** in the **Tools** menu, or click the cloud in the Project panel. It
   is the same in 2D and in 3D projects.
2. Choose what you need on the left, and a site above the list.
3. Type what it is called and press Enter. Scroll to see more.
4. Click a picture. You see who made it, its license, what it is about, and the versions
   that you can choose from. **Listen** plays a sound, and **Open page** opens the asset on
   its site.
5. Click **Download**. You can close the window meanwhile.

Then one more click uses it:

| Asset | What the button does |
| --- | --- |
| Material | Applies it to the selected parts. If you select them first, the download does that at once. |
| Sky | Makes it the panorama of the scene's [Environment3D](component-environment3d.md). It adds one if there is none. |
| 3D model | Adds it to the middle of the Scene View. |
| Picture | Adds a [Sprite2D](component-sprite2d.md). In 3D it becomes the texture of the selected parts. |
| Sound or music | Adds an entity with a [SpatialSound2D](component-spatialsound2d.md) or an [AudioSource3D](component-audiosource3d.md). |
| Font | Uses it for the selected texts. |

A pack with many files shows all of them, each with a button of its own.

## Where the files go

Each asset has a folder: `assets/<type>/<library>/<asset>`, such as
`assets/materials/ambientcg/Bricks105`. Its files are ordinary files of your project, so
exported games have them, and they stay if you remove the plugin.

- **Download again**, the arrow next to the button, replaces the folder, also files that
  you changed. A download that fails or is stopped changes nothing.
- Archives are unpacked if they are `.zip`. Others, such as `.7z`, stay as they are.
- Only pictures, models, sounds, fonts and texts are kept. Archives on the web can also
  have programs and scripts in them, which must not become part of your game.

## Licenses

The colored dot in front of a license says what it asks of you:

| Color | Meaning | Examples |
| --- | --- | --- |
| Green | Use it for anything, without credit. | CC0, public domain |
| Blue | Give credit in your game. | CC-BY, OGA-BY, OFL, MIT |
| Yellow | Give credit, and share what you make from it under the same license. | CC-BY-SA, GPL |
| Red | Not for every game. Read the license first. | CC-BY-NC, CC-BY-ND |
| Gray | The site does not say, or it is not looked up yet. | |

If an asset has several licenses, you can choose one of them, so the dot is that of the
freest. The menu next to the search field hides assets that ask for more than you want.
OpenGameArt shows the license only on the page of an asset, so it appears when you click
the asset.

Every asset has a `SOURCE.txt` in its folder, with its title, author, page, license and
the credit to give. NeoLOVE collects them in `assets/CREDITS.txt`, sorted by what the
licenses ask, and updates that file with each download. A game can show it:

::: tabs
== Luau

```luau
local credits = fs.readFile("assets/CREDITS.txt")
```

== Python

```python
from neolove import fs

credits = fs.readFile("assets/CREDITS.txt")
```

:::

If you write an `assets/CREDITS.txt` yourself, NeoLOVE leaves it alone.

:::warning
NeoLOVE reads licenses from the sites, and does not check them. For a game that you sell,
look at the page of every asset that you use.
:::

## Related pages

- [Libraries of assets](plugins.md#libraries-of-assets), to add a site of your own
- [The material picker](rendering-3d.md#the-material-picker)
- [Assets API](assets.md)
