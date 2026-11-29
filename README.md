# Self-Forming Threads for SolidCraft

Self-Forming Threads is a SolidCraft desktop plugin that cuts three-rib pilot holes in FDM-printed parts. A standard machine screw forms threads in the ribs on its first installation. The spaces between the ribs give displaced plastic room to move. The profile is based on Thomas Sanladerer’s self-forming thread design. [Video demonstration](https://www.youtube.com/watch?v=HgEEtk85rAY&t=309s) · [Companion article](https://toms3d.org/2025/01/14/a-better-way-to-add-threads-to-your-3d-prints/)

I take no credit, this plugin was developed with GPT 6.2 in OpenAI Codex

## Install

Requires **SolidCraft desktop 0.51.2 or newer**. If you cloned the repository, [build the installation ZIP](#build-and-test) first.

Open **Preferences → Plugins → Install plugin…** and choose `self-forming-threads-0.6.0.zip`. Confirm replacement if an earlier version is installed. The plugin requests access to the open design only.

## Cut pilot holes

For exact placement or a batch, create and finish a 2D sketch with points on the entry face before opening the plugin.

1. On the **Model** tab, open **Self-Forming Threads** in the **Plugins** group.

   ![Self-Forming Threads button in the Model ribbon](docs/screenshots/Screenshot%202026-11-29%20130156.png)

2. Click **Entry face**, then pick the flat face where the holes should start.

   ![Plugin dialog with the Entry face picker active](docs/screenshots/Screenshot%202026-11-29%20130240.png)

3. Under **Center sketch points**, select up to 24 points. Each point places one hole with the same settings. Leave the list empty to place one hole at the face click.

   ![One center sketch point selected with an M3 blind-hole preview](docs/screenshots/Screenshot%202026-11-29%20130316.png)

4. Choose **Metric** or **Imperial** under **Thread system**, then set the screw size, hole depth, and lead-in. Enable **Through all** to cut through the selected body. Add [bolt clearance](#bolt-clearance) or a [bolt head recess](#bolt-head-recess) as needed.
5. Use **Rib rotation** to orient the profile if needed. At zero rotation, one rib points toward −Z projected onto the entry face. On a horizontal face, it points along the sketch X axis.
6. Check the orange **Preview** and click **Run**. The plugin adds native sketches and cut features to the timeline. One undo reverses the batch.

### Preview and finished cut

From above, the M3 preview shows the three ribs just below the round lead-in.

![Top view of the M3 preview showing three ribs around the opening](docs/screenshots/Screenshot%202026-11-29%20130532.png)

After running the plugin, **Inspect → Section** shows the tapered entrance and the bottom of the blind hole.

![Section view of the finished M3 blind hole](docs/screenshots/Screenshot%202026-11-29%20130733.png)

## Supported sizes

- **Metric** shows 20 sizes from M1.5 × 0.35 to M12 × 1.75, with the pitch shown beside each diameter. [TR Fastenings metric tables](https://www.trfastenings.com/knowledge-base/thread-geometries/metric-coarse-standard) · [R&N special metric sizes](https://s33.sussextool.com/c/uploads/2022/07/RN-Catalog-2013.pdf) · [SFX micro sizes](https://sfxtec.com/micro-screws/)
- **Imperial** shows 35 UNC and UNF choices, from #0-80 UNF through 3/4 inch. Each choice includes its threads per inch and series. [Walter threading compendium](https://cdn2.walter-tools.com/files/a5ea48ae-5fa6-0161-3cb3-0ac22248a0fb/52e83cdf-d0c3-4402-ba25-c66f1f4c29b5/technical-compendium-threading-2024-en.pdf)

Hole dimensions are in millimeters for both systems. **Custom** is available in either list.

<details>
<summary>Metric and Imperial examples</summary>

**Metric** with M12 × 1.75 selected.

![Metric M12 × 1.75 pilot-hole preview](docs/screenshots/Screenshot%202026-11-29%20130413.png)

**Imperial** with 1/4-20 UNC selected.

![Imperial 1/4-20 UNC pilot-hole preview](docs/screenshots/Screenshot%202026-11-29%20130447.png)

</details>

### Starting dimensions

| Screw | Relief diameter | Rib-tip diameter |
| --- | ---: | ---: |
| M3 | 3.20 mm | 2.40 mm |
| M4 | 4.20 mm | 3.20 mm |
| M5 | 5.20 mm | 4.00 mm |

The relief diameter starts at the screw's nominal diameter plus 0.20 mm. The rib-tip diameter is the diameter of the circle tangent to the three rib tips. For the new presets it starts at the nominal diameter minus 1.10 times the pitch. M3, M4, and M5 use the original dimensions shown above. **Diameter adjustment** adds the same amount to both dimensions. Choose **Custom** to edit them independently.

The default 0.60 mm lead-in tapers into the ribs. It starts below any clearance bore or head recess in the pilot body. Set the lead-in to zero for the full rib profile at the transition. A fixed-depth cut reaches the far side if the wall is thinner than the chosen depth.

### Bolt clearance

**Clearance depth** cuts a smooth bore from the entry face into the pilot-hole body. Leave it at zero for a pilot hole that starts at the face.

To drill mating parts in place, pick the entry face on the body that should hold the threads. Then use **Clearance bodies above** to select the separate bodies on the screw-entry side of that face. The plugin cuts round through-holes in those bodies at the same centers as the pilot holes, including across gaps. If the entry face is covered, hold the left mouse button over the stack and pick the entry face from **Select Other**. [SolidCraft selection controls](https://github.com/tangency-labs/solidcraft/blob/v0.51.2/docs/control-protocol.md#ui)

**Clearance diameter** applies to both cuts. Zero uses the adjusted relief diameter plus 0.30 mm. Enter a diameter to fit a specific fastener or print tolerance.

For a blind hole, **Blind depth** is the total cut depth from the entry face. A 3 mm clearance depth in an 8 mm blind hole leaves 5 mm for the lead-in and ribs. For a through hole, set the clearance depth so the part still has material for all three ribs below the transition.

These presets are starting values. Fit and durability still need a test print with your filament, printer settings, hole orientation and screws. For a quick fit check, compare the default against a diameter adjustment of +0.15 mm on a scrap part printed in the same orientation.

### Bolt head recess

**Head recess depth** adds a flat-bottomed counterbore at every hole center. Set it to the measured head height for a nominally flush fit, or increase it to seat the head below the surface. Zero disables the recess. Set **Head recess diameter** to the measured head diameter plus any fit allowance you want.

On a single part, the recess starts at **Entry face**. If you want a narrower, smooth shank bore between the recess and the ribs, set **Clearance depth** greater than **Head recess depth**. Both are measured from the entry face.

For stacked parts, select the mating bodies under **Clearance bodies above**, then pick the exposed face of the outermost body under **Head seat face**. The recess is measured from that face. Leave enough material below it for the head to bear on the flat shoulder.

## Build and test

With Rust, `wasm-tools`, and `solidcraft-cli` on your `PATH`, run these commands from the repository root in PowerShell 7.

```powershell
rustup target add wasm32-unknown-unknown
pwsh -File ./build.ps1
```

The build compiles the WebAssembly component, runs the SolidCraft plugin tests, and validates the installation ZIP in `dist/`. The tests cover the hole geometry, batch placement, and rejected inputs.

## Source layout

- The Rust plugin resolves pick locations and creates the SolidCraft sketches and cuts. [src/lib.rs](src/lib.rs)
- The plugin manifest defines the dialog, preset list, and permitted SolidCraft commands. [plugin.json](self-forming-threads/plugin.json)
- The test cases exercise the plugin on designs generated from SolidCraft command scripts. [Test cases and fixtures](self-forming-threads/tests)

## License

The original plugin code is dedicated to the public domain under CC0 1.0 Universal. You can use, modify, and share it for personal or commercial purposes without credit. [License text](LICENSE) · [Creative Commons CC0 deed](https://creativecommons.org/publicdomain/zero/1.0/)

The vendored WIT interface retains the upstream MIT and Apache 2.0 licenses in `wit/`. [SolidCraft v0.51.2 interface](https://github.com/tangency-labs/solidcraft/blob/v0.51.2/crates/craft-plugin/wit/plugin.wit)
