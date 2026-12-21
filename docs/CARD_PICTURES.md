# How to make your own pictures

Open your game and choose **Game settings → Card pictures → Add a source**. To try one picture, put a file such as `ABC-001.png` in an empty folder, replacing `ABC-001` with a card ID from your game. Choose **Use a folder**, name the source and select the folder. Select its name under **Card source**. Open the card in the game to check the result.

Use only pictures you have the right to use. TCGgym copies pictures to this computer. It does not upload your pictures or share them with other players. Changing a picture has no effect on the rules.

## Prepare the images

| Setting | What to use |
| --- | --- |
| File type | PNG (`.png`), JPEG (`.jpg` or `.jpeg`) or WebP (`.webp`). The contents must match the extension. |
| Shape and size | For a full card, try **600 × 840 pixels**, matching the table’s **5∶7** portrait shape. This is a suggestion. Games that show only an artwork window can use a different shape. Keep important details away from the edges because the frame may crop the image. |
| Import limits | At most **8 MiB** (8,388,608 bytes) per image and **4,096 pixels** on either side. The decoder also has a 96 MiB allocation limit. If a large image fails to load, resize it before importing. |
| Colour | Use sRGB for predictable colours. The importer does not require a particular colour profile. |
| Transparency | PNG and WebP can have transparent areas. These let the background show through. JPEG has no transparency. |

These limits apply to **Card pictures**. A game can offer separate controls in **Card look** for backs or special cards.

## Name each file

Use the exact card ID, including hyphens and leading zeroes. For example, the card with ID `ABC-001` can use `ABC-001.webp`. Keep the extension lowercase. Match the ID’s case even if your computer accepts other spellings. Lookups on case-sensitive disks and paths inside packages are case-sensitive.

Each game defines its own IDs. An alternate print gets a separate filename only when the game assigns it a distinct ID. Adding a suffix yourself does not create a variant. For two designs with the same ID, put one in each of two sources and change their order.

See the [card ID and special picture guide for One Piece](https://github.com/pyrotank41/tcggym-onepiece-cards/blob/main/PICTURES.md). For other games, check the card list and the game maker’s guide.

## Add a source

### Use a folder

Put the files directly inside the folder you select. For example, a folder called `My pictures` could contain `ABC-001.png` and `ABC-002.webp` side by side. The importer skips subfolders and symbolic links. No manifest is needed.

TCGgym copies files matching the installed game’s card IDs. At least one must match. A folder import can copy up to **10,000 pictures** totalling **1.5 GiB**. Keep one picture per ID in a folder. If several match, TCGgym checks `.png`, `.jpg`, `.jpeg`, then `.webp` in that order.

The original folder is not watched. To refresh the copy, choose **Update** beside the source and select the folder again.

### Import file

Choose a **.tcgart** picture package. For a few loose images, use **Use a folder** instead. The easiest way to make a package is [Share a package](#share-a-package).

A package must be for this game and include at least one ID in its installed card list. TCGgym checks every entry before installing it. The package can contain up to **10,000 images** and must be at most **1.5 GiB** (1,610,612,736 bytes), including the manifest and ZIP overhead.

### Add from link

Paste a direct HTTPS link such as `https://example.org/pictures/my-set.tcgart`. The same package checks and size limits apply.

- Use a public domain on the standard HTTPS port. IP addresses, private network destinations, embedded usernames or passwords, and URL fragments are refused.
- The path must end in `.tcgart`. A query string is allowed. The complete link can be up to 4,096 bytes.
- The server must return the package itself in a successful response with an accurate, positive `Content-Length`. Redirects, sign-in pages and download pages do not work.

Name the source, paste the link and choose **Download & import**. Select its name under **Card source** to use it. Leave **Save link on this computer** selected to reuse the address. Choose **Update** to check or change it and **Update pictures** to download a replacement. Linked sources update only when you ask. The installed copy stays available offline if a download fails.

For a one-time import, clear the checkbox. Links with a query string are always one-time imports because they may contain private information. For those and older imports, paste the link again when updating.

## Choose which picture appears

Choose one **Card source** for this game. TCGgym is the default where available. If you already had multiple sources, the first one remains selected. A missing picture shows a placeholder. The app never pulls a replacement from another source.

**Open folder** shows the local copies. Give each new custom source a unique name. Its folder uses a safe version of that name followed by a unique ID. **Remove** deletes that copy and its saved link. Your originals and other sources stay in place.

## Share a package

In **Game settings → Card pictures**, expand **Share a package**, choose **Export package** and save the `.tcgart` file. The file stays on this computer until you share it yourself.

The export includes a manifest and the matching pictures from the selected custom source only. It excludes hosted pictures, decks, saves, replays, logins, source addresses and folder paths.

Only share images you have permission to redistribute. Export preserves the original image bytes, including any embedded metadata. Remove private metadata before importing if you plan to share.

### Package format for tool makers

A `.tcgart` file is a ZIP archive using **Store** (no compression) for every entry. Include only `manifest.json` at the root and the listed image files under `images/`. Omit directory entries, encryption, duplicate names and extra files. Renaming an ordinary ZIP is not enough.

The UTF-8 JSON manifest is limited to **2 MiB**. Use exactly these fields.

| Field | Required value |
| --- | --- |
| `format` | The string `tcggym-art-v1` |
| `game` | The exact value of `game` in the game’s rules manifest |
| `images` | An array with one object per image |
| `images[].id` | The card ID. Use 1–32 ASCII letters, digits, hyphens, underscores or periods. Start with a letter or digit and avoid consecutive periods. The game can restrict IDs further. |
| `images[].ext` | `png`, `jpg`, `jpeg` or `webp`, without a leading period |
| `images[].bytes` | The exact file size in bytes as an integer |
| `images[].sha256` | The SHA-256 digest of the image file’s bytes as 64 lowercase hexadecimal characters |

For an entry with ID `ABC-001` and extension `png`, the exact archive path is `images/ABC-001.png`. A package cannot repeat an ID, even with different capitalization or extensions.
