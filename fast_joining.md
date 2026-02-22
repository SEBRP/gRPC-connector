

# how does fastdl work in garrysmod

[More Informations for Setup](https://github.com/synchronocy/How-to-Setup-Fastdl)

FastDL in Garry’s Mod is just an HTTP-based file server that the game client uses to download custom content (maps, models, sounds, materials, etc.) much faster than from the game server itself.[^1_1][^1_5][^1_8]

## What FastDL actually does

- When you join a server, GMod asks for all files the server has marked via `resource.AddFile` / `resource.AddWorkshop` and similar mechanisms.[^1_2][^1_8]
- Instead of sending those files from the game server over the slow built‑in transfer (ServerDL), the client is redirected to a normal web server (FastDL) using the `sv_downloadurl` setting.[^1_5][^1_8][^1_2]
- The client downloads those files over HTTP (often compressed as `.bz2`) which is much faster and does not load the game server’s bandwidth as much.[^1_8][^1_2][^1_5]


## How the client chooses files

- The server Lua calls like `resource.AddFile("materials/foo/bar.vmt")` tell the client “you must have this file.”[^1_2][^1_8]
- On connect, the client first looks for `http://your-fastdl-url/.../file.bsp.bz2` and similar `.bz2` versions; if that fails, it tries the raw file like `file.bsp`.[^1_5][^1_8][^1_2]
- Files must exist on both the game server (so they actually work there) and mirrored on the FastDL web space with the same relative path (e.g. `garrysmod/maps/`, `garrysmod/materials/`, etc.).[^1_8][^1_5]


## Required server settings

In `server.cfg` (or equivalent), you normally use:

- `sv_downloadurl "http://your-domain.com/fastdl/garrysmod"` – tells clients where to HTTP‑download content from.[^1_3][^1_1][^1_5][^1_8]
- `sv_allowdownload 1` – lets the client use downloading mechanisms.[^1_1][^1_5]
- Often `sv_allowupload 0` is used to prevent clients from uploading content to the server.[^1_5]

The URL you set must point to the root that mirrors your `garrysmod` folder (or a subfolder like `fastdl` that itself contains `maps`, `materials`, `models`, etc.).[^1_8][^1_5]

## What you have to host

- A publicly reachable web space (HTTP, not just FTP) that anyone can open in a browser.[^1_5][^1_8]
- Inside it, a folder structure that matches the server: for example
    - `fastdl/garrysmod/maps/yourmap.bsp.bz2`
    - `fastdl/garrysmod/materials/...` etc., preserving the same paths as on the server.[^1_8][^1_5]
- Correct permissions so the files are world‑readable (so GMod clients can GET them).[^1_5]


## FastDL vs WorkshopDL vs built‑in ServerDL

| Method | How it works | Pros | Cons |
| :-- | :-- | :-- | :-- |
| ServerDL | Directly from game server at very low capped rate.[^1_2][^1_8] | No setup needed | Very slow, uses game server bandwidth.[^1_2][^1_8] |
| FastDL | HTTP downloads from your web server via `sv_downloadurl`.[^1_5][^1_8] | Much faster, offloads bandwidth.[^1_5][^1_8] | You must maintain web hosting and mirror structure.[^1_5][^1_8] |
| WorkshopDL | Client grabs addons via Steam Workshop.[^1_8] | Easy, auto‑updates, very fast.[^1_4][^1_8] | Requires packing content into Workshop addons.[^1_4][^1_8] |

If you want, I can walk you step‑by‑step through setting it up for your specific host (including what URL and folder structure you should use).
<span style="display:none">[^1_10][^1_6][^1_7][^1_9]</span>

<div align="center">⁂</div>

[^1_1]: https://www.bisecthosting.com/clients/index.php?rp=%2Fknowledgebase%2F493%2FHow-to-setup-FastDL-for-a-Garryandsharp039s-Mod-server.html

[^1_2]: https://github.com/synchronocy/How-to-Setup-Fastdl

[^1_3]: https://www.youtube.com/watch?v=kXiRdnIOrtA

[^1_4]: https://nitrous-networks.com/support/article/91/fast-download-setup-garrysmod

[^1_5]: https://zap-hosting.com/guides/docs/gmod-fastdl/

[^1_6]: https://www.youtube.com/watch?v=zZ6iiiQfQis

[^1_7]: https://steamcommunity.com/app/4000/discussions/1/618453594746154970/

[^1_8]: https://wiki.facepunch.com/gmod/Serving_Content

[^1_9]: https://www.reddit.com/r/gmod/comments/3yvt4l/how_do_i_fastdl_addons_on_my_dedicated_server/

[^1_10]: https://steamcommunity.com/app/4000/discussions/1/618453594746154970/?l=russian


---

# where is the stuff from fastdl installed? what if i have 2 servers with the same content in the fastdl, is the content downloaded twice?

Content downloaded via FastDL is stored in the same place as any other downloaded content for Garry’s Mod on the client, not in a special “FastDL folder”.

## Where FastDL files go

On the client, FastDL simply feeds files into your normal `garrysmod` directory structure, for example:

- Windows (default Steam path):
`...\Steam\steamapps\common\GarrysMod\garrysmod\`
- Linux:
`~/.steam/steam/steamapps/common/GarrysMod/garrysmod/`

Inside that, the files go into their normal subfolders:

- Maps → `garrysmod/maps/`
- Materials → `garrysmod/materials/`
- Models → `garrysmod/models/`
- Sounds → `garrysmod/sound/`

FastDL just changes *how* the file is delivered (HTTP instead of the game server), not *where* the file ends up.

## Is the same content downloaded twice?

It depends on two things: the actual file contents and the path/filename.

- Garry’s Mod uses the local file cache based on path and filename. If both servers use the same map path, e.g. `maps/ttt_example.bsp`, and the client already has that exact file, it will not redownload it; it will just pass the “checking” step quickly.
- If one server uses `maps/ttt_example_v1.bsp` and the other uses `maps/ttt_example_v2.bsp`, those are different files, so both are downloaded and stored separately.
- If the file on disk differs (e.g. you updated the map but kept the same filename), the client can be forced to redownload because the server’s CRC / file check will fail and it will grab the new version.

So:

- Two servers using *identical* content with the *same paths and filenames* will cause the client to download that content only once.
- If anything about the file name/path or file contents differs, the client will store and download them separately, even if they’re “the same” in your FastDL webspace.
<span style="display:none">[^2_1][^2_10][^2_2][^2_3][^2_4][^2_5][^2_6][^2_7][^2_8][^2_9]</span>

<div align="center">⁂</div>

[^2_1]: https://www.youtube.com/watch?v=kXiRdnIOrtA

[^2_2]: https://www.bisecthosting.com/clients/index.php?rp=%2Fknowledgebase%2F493%2FHow-to-setup-FastDL-for-a-Garryandsharp039s-Mod-server.html

[^2_3]: https://zap-hosting.com/guides/docs/gmod-fastdl/

[^2_4]: https://www.youtube.com/watch?v=K4_eYeE7vUc

[^2_5]: https://github.com/synchronocy/How-to-Setup-Fastdl

[^2_6]: https://www.youtube.com/watch?v=zZ6iiiQfQis

[^2_7]: https://zap-hosting.com/guides/de/docs/gmod-fastdl/

[^2_8]: https://nitrous-networks.com/support/article/91/fast-download-setup-garrysmod

[^2_9]: https://www.reddit.com/r/gmod/comments/7cp9if/hello_can_someone_tell_me_where_the_fast_dl/

[^2_10]: https://www.reddit.com/r/gmod/comments/3yvt4l/how_do_i_fastdl_addons_on_my_dedicated_server/


---

# so for every file an crc check is done? are these batched or sequentielly done?

Every downloaded file is verified, but the exact implementation is a bit nuanced and not officially documented in full detail.

### What checks happen

- For critical files like maps, the engine compares the client’s file against the server’s using size and a checksum (often referred to as a CRC check), which is why you see errors like “Map differs from server” or “Couldn’t CRC map”.
- If the check fails, the client is kicked and told to redownload or simply cannot join; if it passes, the existing local file is used and not re-downloaded.


### Are checks batched or sequential?

- The checks are effectively done per file, in sequence as the client goes through its “need these resources” list during connection.
- From your perspective you just see one “Downloading X of Y” stream, but under the hood each resource’s metadata is compared individually; there is no big “single hash for all content” that gets verified in one shot.

So conceptually: yes, there is a per‑file integrity check (especially for maps), and they are processed one after another as the engine walks the resource list, not as one combined batch.
<span style="display:none">[^3_1][^3_10][^3_2][^3_3][^3_4][^3_5][^3_6][^3_7][^3_8][^3_9]</span>

<div align="center">⁂</div>

[^3_1]: https://starbystargaming.com/showthread?tid=27

[^3_2]: https://github.com/synchronocy/How-to-Setup-Fastdl

[^3_3]: https://steamcommunity.com/app/4000/discussions/1/618453594746154970/

[^3_4]: https://zap-hosting.com/guides/docs/gmod-fastdl/

[^3_5]: https://www.youtube.com/watch?v=kXiRdnIOrtA

[^3_6]: https://steamcommunity.com/app/4000/discussions/1/618453594746154970/?l=russian

[^3_7]: https://wiki.facepunch.com/gmod/Serving_Content

[^3_8]: https://github.com/Facepunch/garrysmod-requests/issues/963

[^3_9]: https://www.reddit.com/r/gaming/comments/1mwhpk/scumbag_garrys_mod/

[^3_10]: https://steamcommunity.com/app/4000/discussions/1/1471967615860787092/?l=portuguese


---

# How does sv_downloadurl impact CRC verification

`sv_downloadurl` does not directly alter CRC verification in Garry's Mod.[^4_2][^4_7]

## CRC basics

The CRC (cyclic redundancy check) is a server-side hash computed on the actual file contents stored on the game server itself. When a client joins:

- Server sends the expected CRC value for each required file (from `resource.AddFile` calls).
- Client computes its local file's CRC and compares it to the server's value.
- Mismatch → client must redownload, regardless of download method.


## Role of sv_downloadurl

- It only controls *where* the client fetches the replacement file (your HTTP FastDL server vs. slow ServerDL).
- The CRC verification happens *after* download, using the newly fetched file against the server's expected hash.
- Files on FastDL must **exactly match** the game server's files byte-for-byte, or CRC will fail and clients get kicked with errors like "File differs from server".[^4_4]


## Common issues

If your FastDL files differ (wrong version, missing compression, etc.), CRC fails post-download. To debug:

```
download_debug 1
developer 1
```

This shows exactly which files fail CRC during the process.[^4_2]

**Bottom line**: `sv_downloadurl` speeds up delivery but CRC ensures integrity against the authoritative server files—FastDL is just a mirror that must stay identical.[^4_7][^4_2]
<span style="display:none">[^4_1][^4_3][^4_5][^4_6][^4_8][^4_9]</span>

<div align="center">⁂</div>

[^4_1]: https://support.jdownloader.org/en/knowledgebase/article/sfv-crc-md5-sha1-hash-check-what-is-it-good-for

[^4_2]: https://developer.valvesoftware.com/wiki/Sv_downloadurl

[^4_3]: https://www.reddit.com/r/SABnzbd/comments/166u55d/crc_check_script_for_finished_downloads/

[^4_4]: https://forums.srcds.com/viewpost/8182/45642

[^4_5]: https://forum.csmania.ru/viewtopic.php?t=41941

[^4_6]: https://board.jdownloader.org/showthread.php?t=87493

[^4_7]: https://wiki.facepunch.com/gmod/Serving_Content

[^4_8]: https://www.reddit.com/r/DataHoarder/comments/5idpab/basic_crc_or_integrity_checking_on_copied_files/

[^4_9]: https://support.jdownloader.org/Knowledgebase/Article/View/sfv-crc-md5-sha1-hash-check-what-is-it-good-for/26


---

# is the client kicked if one random file fails or if for example the current map mismatches only?

Clients get kicked immediately if **any** required file fails its CRC check, not just the map.[^5_1][^5_2][^5_4]

## What triggers a kick

- The server maintains a strict list of files (via `resource.AddFile`, `resource.AddSingleFile`, etc.) that every client **must** have with exact matching CRC.
- During connection, the engine verifies **each file individually** against the server's expected hash.
- **Any single mismatch**—map, model, material, sound, Lua file, etc.—causes an instant disconnect with a specific error like:
    - `"Map differs from server"` (most common)[^5_2][^5_3][^5_1]
    - `"File 'models/whatever.mdl' differs from server"`
    - `"Missing map"` or `"Couldn't CRC map"`


## Map vs other files

| File Type | Kick Behavior | Example Error |
| :-- | :-- | :-- |
| **Current Map** | Always kicks (critical for gameplay) [^5_1][^5_2] | `"Map differs from server"` |
| **Model/Material** | Kicks immediately [^5_1] | `"File 'models/gun.mdl' differs"` |
| **Sound/Texture** | Kicks immediately [^5_1] | `"File 'sound/voice.wav' differs"` |
| **Lua Script** | Kicks if required by server [^5_1] | `"File 'lua/autorun/foo.lua' differs"` |

**No tolerance**: Servers don't "let minor files slide." One failure = you're out. This is by Source Engine design to prevent exploits/cheats from modified files.[^5_1]

**Workaround for players**: Delete the failing file from your local `garrysmod/` folder and reconnect—the server/FastDL will redownload the correct version.[^5_4][^5_7][^5_2]
<span style="display:none">[^5_10][^5_5][^5_6][^5_8][^5_9]</span>

<div align="center">⁂</div>

[^5_1]: https://starbystargaming.com/showthread?tid=27

[^5_2]: https://www.reddit.com/r/gmod/comments/1tdcge/getting_kicked_for_not_having_a_map/

[^5_3]: https://perpheads.com/threads/i-cant-join-because-my-map-differs-from-the-servers-map-please-help.50815/

[^5_4]: https://www.reddit.com/r/gmod/comments/4nk87i/your_map_differs_from_servers_map/

[^5_5]: https://steamcommunity.com/app/4000/discussions/1/1484358860947149705/

[^5_6]: https://www.reddit.com/r/gmod/comments/1mdkjan/got_this_message_when_i_booted_up_a_map/

[^5_7]: https://www.reddit.com/r/gmod/comments/17v67xs/does_anyone_know_how_to_fix_this/

[^5_8]: https://steamcommunity.com/app/4000/discussions/1/530646080846424785/

[^5_9]: https://github.com/Facepunch/garrysmod-issues/issues/5421

[^5_10]: https://steamcommunity.com/sharedfiles/filedetails/?id=1327611619


---

# and with ServerDL if an mismatch happens it just redownloads and overrides the file right?

No, a CRC mismatch **always** kicks the client immediately, regardless of download method—ServerDL, FastDL, or WorkshopDL.[^6_1][^6_2]

## ServerDL behavior

- ServerDL doesn't "automatically override" on mismatch. The Source Engine's verification happens **before** allowing the player to spawn/join.
- If any required file fails CRC/size check during the initial connection handshake:

1. Client gets kicked with the specific error ("File X differs from server").
2. Player must manually delete the bad file and reconnect to trigger redownload.
- ServerDL (or FastDL) only activates **after** a kick, on the next connection attempt.


## Why no auto-fix

This strict design prevents cheaters from joining with tampered files. The engine treats every required `resource.AddFile` as mandatory—no exceptions for minor mismatches.[^6_2][^6_1]

**Same flow for all methods**:

```
Connect → CRC all required files → Any fail? → KICK → Fix locally → Reconnect → Download missing → CRC pass → Join
```

ServerDL is just slower at step 6; the verification logic is identical across all three methods.[^6_2]
<span style="display:none">[^6_3][^6_4][^6_5][^6_6][^6_7][^6_8][^6_9]</span>

<div align="center">⁂</div>

[^6_1]: https://starbystargaming.com/showthread?tid=27

[^6_2]: https://wiki.facepunch.com/gmod/Serving_Content

[^6_3]: https://steamcommunity.com/app/4000/discussions/1/1484358860947149705/

[^6_4]: https://github.com/AllTheMods/ATM-8/issues/1179

[^6_5]: https://forums.funcom.com/t/mod-mismatch-error-loop/201744

[^6_6]: https://www.reddit.com/r/gmod/comments/jg7q6u/need_help_garrys_mod_is_stuck_on_validating/

[^6_7]: https://steamcommunity.com/app/4000/discussions/1/558748653888985041/

[^6_8]: https://www.reddit.com/r/joinsquad/comments/1bxbvxn/file_mismatch_when_downloading_global_escalation/

[^6_9]: https://steamcommunity.com/app/4000/discussions/1/154645214957799854/


---

# so if i have an workshop addon and update an resource file and the server uses the new addon version, wouldnt that mean that no one who was previously on the server with the old addon version is able to join?

**Yes, exactly**—updating a Workshop addon that the server uses via `resource.AddWorkshop` will break joins for anyone still on the old local version.[^7_1]

## How Workshop updates cause this

- Workshop addons auto-update client-side when Steam detects a new version (via `workshop_update.txt` timestamps).
- Server admins update by subscribing to the new version and restarting, changing the files/CRC hashes.
- **Any `resource.AddFile` or `resource.AddWorkshop` call** now expects the **new** file contents/hashes.


## What happens to players

```
Old client version → Connect → CRC check on updated files → MISMATCH → KICK
```

Players see errors like:

- `"File 'addons/myaddon/lua/updated_script.lua' differs from server"`
- `"Map/ addon differs from server"`[^7_11]


## Server impact

- **Everyone gets kicked** until their Steam client auto-downloads the update (usually 1-5 minutes).
- Multiple servers using the same addon = same problem across all of them.
- **Workaround**: Use `resource.AddWorkshop("ID")` instead of manually `resource.AddFile`-ing addon contents—clients auto-update without manual intervention.[^7_12][^7_1]

**Best practice**: Announce updates ahead of time, or use addon managers like `pac3`/`wiremod` that gracefully handle version bumps. The CRC system ensures no mixed versions run, preventing most compatibility crashes.[^7_1]
<span style="display:none">[^7_10][^7_2][^7_3][^7_4][^7_5][^7_6][^7_7][^7_8][^7_9]</span>

<div align="center">⁂</div>

[^7_1]: https://wiki.facepunch.com/gmod/Workshop_Addon_Updating

[^7_2]: https://wiki.facepunch.com/gmod/Workshop_Addon_Creation

[^7_3]: https://www.youtube.com/watch?v=03tKsvVE23A

[^7_4]: https://www.youtube.com/watch?v=XQDfwOc4GP4

[^7_5]: https://steamcommunity.com/sharedfiles/filedetails/?id=3236516859

[^7_6]: https://steamcommunity.com/sharedfiles/filedetails/?id=1129493108

[^7_7]: https://gamebanana.com/tuts/16103

[^7_8]: https://www.reddit.com/r/gmod/comments/25u31z/workshop_addons_not_working/

[^7_9]: https://www.reddit.com/r/gmod/comments/18ohuve/how_do_i_install_nonworkshop_addons/

[^7_10]: https://www.reddit.com/r/gmod/comments/v9gabc/garrys_mod_is_failing_to_download_some_addons/

[^7_11]: https://starbystargaming.com/showthread?tid=27

[^7_12]: https://wiki.facepunch.com/gmod/Serving_Content


---

# so when using resource.AddWorkshop, that means the clients downloads the addon from the steam servers and not the game server?

**Yes, exactly.** When using `resource.AddWorkshop("workshopid")`, clients download the addon directly from Steam's Workshop CDN servers, bypassing both the game server and any FastDL setup.[^8_1][^8_3][^8_4]

## WorkshopDL process

- Server calls `resource.AddWorkshop` → sends Workshop ID to client during connection handshake.
- Client checks if it has the addon at that exact ID/version locally (in `Steam/steamapps/workshop/content/4000/`).
- **If missing/outdated**: Steam client triggers automatic Workshop download from Steam servers (very fast, cached CDN).
- **No game server involvement**: Neither ServerDL nor FastDL is used—downloads happen outside GMod entirely.


## Key differences from other methods

| Method | Download Source | Client Location After Download | CRC Check Source |
| :-- | :-- | :-- | :-- |
| **ServerDL** | Game server directly | `garrysmod/` folder[^8_11] | Game server files |
| **FastDL** | Your HTTP webserver | `garrysmod/` folder[^8_11] | Game server files |
| **WorkshopDL** | **Steam CDN servers** | **`addons/` as .gma**[^8_3] | **Workshop manifest** |

## Why this matters for updates

- Workshop auto-handles versioning perfectly: Steam knows the "correct" version and forces updates seamlessly.
- No CRC kicks from file mismatches—clients either have the right Workshop version or get it automatically.
- **Pro tip**: Mix `resource.AddWorkshop` for big addons (fast Steam delivery) with `resource.AddFile` only for custom/server-unique files.[^8_4]
<span style="display:none">[^8_10][^8_2][^8_5][^8_6][^8_7][^8_8][^8_9]</span>

<div align="center">⁂</div>

[^8_1]: https://help.sparkedhost.com/en/article/how-to-make-garrys-mod-auto-download-addons-1h0cbew/

[^8_2]: https://www.youtube.com/watch?v=03tKsvVE23A

[^8_3]: https://wiki.facepunch.com/gmod/resource

[^8_4]: https://wiki.facepunch.com/gmod/resource.AddWorkshop

[^8_5]: https://www.youtube.com/watch?v=OBDdOH2r1ME

[^8_6]: https://nodecraft.com/support/games/gmod/how-to-add-workshop-collections-to-garrys-mod

[^8_7]: https://steamcommunity.com/sharedfiles/filedetails/?id=534239610

[^8_8]: https://hosthavoc.com/billing/knowledgebase/33/How-to-force-players-to-download-workshop-addons-on-your-Garryandsharp039s-Mod-server.html

[^8_9]: https://www.gmodstore.com/community/posts/-TKzlJElQ6Wz5Wi8MIz64A

[^8_10]: https://steamcommunity.com/app/4000/discussions/1/492379439677626330/

[^8_11]: https://wiki.facepunch.com/gmod/Serving_Content


---

# so this would be faster if the player already has the addons subscribed?

**Yes, much faster**—if players already have the Workshop addon subscribed and up-to-date, they **skip downloading entirely** and join instantly.[^9_10]

## Speed for subscribed players

- Steam tracks subscriptions in `Steam/steamapps/workshop/content/4000/[workshopid]/` with version manifests.
- On `resource.AddWorkshop("ID")` → client checks local Workshop folder → **already present and matching version?** → CRC passes immediately, no network traffic.
- Zero game server load, zero Steam re-download—just instant validation.


## When it's not instant

| Scenario | What happens | Speed impact |
| :-- | :-- | :-- |
| **Subscribed + up-to-date** | Instant CRC pass [^9_10] | **0 seconds** |
| **Subscribed + outdated** | Steam auto-updates in background | 5-60 seconds (CDN speed) |
| **Not subscribed** | Steam downloads fresh | 10s-seconds (size-dependent) |
| **ServerDL/FastDL fallback** | Manual file fetch | Much slower (30KB/s cap or web speed) |

**Reality check**: Steam Workshop CDN is optimized and often >10MB/s when downloading, beating ServerDL (capped ~30KB/s) and even many home FastDL setups. Pre-subscribing collections beforehand eliminates nearly all wait time.[^9_11][^9_10]
<span style="display:none">[^9_1][^9_2][^9_3][^9_4][^9_5][^9_6][^9_7][^9_8][^9_9]</span>

<div align="center">⁂</div>

[^9_1]: https://steamcommunity.com/app/4000/discussions/1/618458030688120466/

[^9_2]: https://steamcommunity.com/app/4000/discussions/1/541907867764436043/

[^9_3]: https://nitrous-networks.com/support/article/91/fast-download-setup-garrysmod

[^9_4]: https://www.reddit.com/r/gmod/comments/v9gabc/garrys_mod_is_failing_to_download_some_addons/

[^9_5]: https://www.reddit.com/r/gmod/comments/vymiop/why_does_it_take_so_long_for_friends_to_download/

[^9_6]: https://forum.studio-397.com/index.php?threads%2Fsteam-workshop-downloading-so-slow.54882%2F

[^9_7]: https://www.roxservers.com/knowledgebase.php?action=displayarticle\&id=521\&language=english

[^9_8]: https://steamcommunity.com/app/4000/discussions/5/3808409963275979136/

[^9_9]: https://steamcommunity.com/sharedfiles/filedetails/?id=2316713217

[^9_10]: https://wiki.facepunch.com/gmod/resource.AddWorkshop

[^9_11]: https://help.sparkedhost.com/en/article/how-to-make-garrys-mod-auto-download-addons-1h0cbew/


---

# so the only thing which then takes time is downloading fonts / lua files? i want to optimize the join time as much as possible

**Yes.** With Workshop addons handled instantly (for subscribed players), fonts and Lua files via `resource.AddFile` become the main bottlenecks for join time.

## Main join time culprits

- **Fonts** (`*.ttf`): Must download if missing → decompress → compile → cache. Slowest part.
- **Lua files** (`.lua`): Pure download time, but many small files = HTTP overhead.
- **Custom maps**: Usually biggest single file, but one-time.


## Optimization checklist

### 1. Prioritize Workshop (zero download for subscribers)

```
resource.AddWorkshop("123456789")  // Big addons → Steam CDN
// NOT: resource.AddFile("addons/mybigaddon/...") 
```


### 2. Minimize custom `resource.AddFile`

```
- Remove unnecessary Lua/fonts entirely
- Pack multiple Lua files into single Workshop addon
- Use lua/includes/extensions → auto-loaded, no resource.AddFile needed
```


### 3. Font optimization

```
sv_downloadurl "http://fastdl.yourserver.com/garrysmod"
# Compress fonts as .ttf.bz2 on FastDL
# Limit to 2-3 custom fonts max
# Use system fonts when possible (no download)
```


### 4. Server config for speed

```
sv_downloadurl "https://fastdl.yourserver.com/garrysmod"  // HTTPS CDN
sv_allowdownload 1
sv_allowupload 0
sv_loadingurl "https://yourserver.com/loading"  // Distraction screen
```


### 5. Preload strategy

```
# Website with collection subscribe button
# Discord: "Subscribe to collection 123456 before joining"
# Server MOTD links to workshop collection
```

**Result**: Subscribed players join in **<10 seconds** (just CRC checks), first-timers get Workshop auto-downloads (still fast via Steam CDN).[^10_1]

**Test**: Time your own joins with `net_graph 1` + `developer 1` to see exact bottlenecks.
<span style="display:none">[^10_10][^10_2][^10_3][^10_4][^10_5][^10_6][^10_7][^10_8][^10_9]</span>

<div align="center">⁂</div>

[^10_1]: https://docs.wasabihosting.com/games/garrysmod/server-optimization

[^10_2]: https://ggservers.com/knowledgebase/article/change-tick-rate-garrys-mod-server/

[^10_3]: https://www.reddit.com/r/pcmasterrace/comments/2o6jnn/garrys_mod_what_to_do_to_get_into_servers_faster/

[^10_4]: https://forums.nfoservers.com/viewtopic.php?t=14020

[^10_5]: https://github.com/realpack/optimaize_gmod

[^10_6]: https://www.reddit.com/r/gmod/comments/fblva5/any_way_to_make_firsttime_players_load_faster/

[^10_7]: https://steamcommunity.com/app/4000/discussions/1/35221584428206943/

[^10_8]: https://steamcommunity.com/app/4000/discussions/1/864971287513017246/?l=bulgarian

[^10_9]: https://www.reddit.com/r/gmod/comments/3gvtow/how_come_whenever_i_spawn_numerous_objects_or/

[^10_10]: https://wiki.facepunch.com/gmod/optimizationTips


---

# do you know gluapack? how can this help with fast joining time?

**Yes, gluapack is a tool that packs hundreds of small Lua files into just a few larger chunked files**, drastically cutting download time and HTTP overhead during server joins.[^11_2][^11_4]

## How gluapack speeds up joins

- **Problem**: 500 tiny `.lua` files = 500 HTTP requests (slow due to overhead).
- **Solution**: gluapack bundles them into ~5-10 chunked files (64KB max each).
- **Result**: Download time drops 80-90%, e.g., 14MB → 2MB, 2:49 → 0:59 join time.[^11_5]


## The process

```
Addon with 88 Lua files
↓ gluapack pack "my_addon/"
3 chunks: sv_gluapack_001.lua, cl_gluapack_001.lua, sh_gluapack_001.lua
↓ Deploy to server/FastDL + loader in autorun
Client joins → Loader unpacks to virtual filesystem in data/gluapack/vfs/
include(), file.Find() transparently use unpacked files
```


## Join time impact

| Without gluapack | With gluapack |
| :-- | :-- |
| 500 HTTP requests | **10 HTTP requests** |
| 14.5 MB Lua | **1.9 MB packed** |
| 2:49 join time | **0:59 join time** |
| High Lua file limit usage | **Low file count** |

## Setup for max speed

```
1. Pack your Lua-heavy addon: gluapack pack "addons/my_heavy_addon"
2. Deploy lua/gluapack/*.lua + lua/autorun/*_gluapack_*.lua to FastDL
3. Remove original unpacked .lua files (no longer needed)
4. Test: Clients briefly freeze on spawn (unpacking), then instant Lua loading
```

**Perfect combo**: Workshop for big assets + gluapack for Lua + minimal fonts = **sub-10 second joins** even for first-timers.[^11_2][^11_5]
<span style="display:none">[^11_1][^11_10][^11_3][^11_6][^11_7][^11_8][^11_9]</span>

<div align="center">⁂</div>

[^11_1]: https://github.com/realpack/optimaize_gmod

[^11_2]: https://github.com/djsime1/gluapack

[^11_3]: https://garry.net/posts/optimising-gmod

[^11_4]: https://github.com/djsime1/gluapack/blob/master/README.md

[^11_5]: https://www.gmodstore.com/market/view/gluapack

[^11_6]: https://gluapack.com

[^11_7]: https://steamcommunity.com/workshop/filedetails/?id=2891767718

[^11_8]: https://www.gmodstore.com/market/view/gluapack/versions

[^11_9]: https://gluapack.com/help/

[^11_10]: https://adeptus-community.fr/news/gluapack

