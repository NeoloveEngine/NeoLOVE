# ambientCG Materials

Adds the free materials of [ambientCG](https://ambientcg.com) to the editor's
material picker, with previews and search. The materials are CC0: use them for
anything, without giving credit.

## Install

In the editor, open **Plugins…** in the menu at the top left, click
**Install a file…** and choose `ambientcg.neoplugin`. In a terminal, inside the
project's folder:

```sh
neolove plugin add ambientcg.neoplugin
```

## Use

1. In a 3D scene, select the parts that should get a material.
2. Click the material swatch on the tool strip, then the **ambientCG** tab.
3. Search, and click a material. It is downloaded and applied to the parts.

Materials go in `assets/materials/ambientcg/<id>/`, with their textures (1K) and a
`SOURCE.txt` that says where they are from. They are files of your project from then
on, so your game keeps them if you remove the plugin.

## Make the package

From the folder of a project that has this folder in `plugins/ambientcg`:

```sh
neolove plugin pack ambientcg
```
