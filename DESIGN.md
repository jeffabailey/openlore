---
version: "alpha"
name: "Canzan"
colors:
  primary: "#000000"
  white: "#ffffff"
  signal-red: "#e5332a"
  beacon-yellow: "#ffc800"
  partner-blue: "#0066cc"
  graphite: "#1d1d1f"
  silver: "#86868b"
  lift-aubergine: "#3b1749"
  lore-forest: "#0b2e23"
  partner-blue-light: "#2997ff"
  paper: "#f5f5f7"
  slate: "#6e6e73"
  hairline: "#d2d2d7"
  hairline-dark: "#424245"
  alert-red: "#c42b23"
  alert-red-light: "#ff6b61"
typography:
  primary:
    fontFamily: "Inter"
  mono:
    fontFamily: "JetBrains Mono"
  display-xl:
    fontFamily: "Inter"
    fontSize: 56px
    fontWeight: 600
    lineHeight: 1.07
    letterSpacing: -0.84px
  display-lg:
    fontFamily: "Inter"
    fontSize: 40px
    fontWeight: 600
    lineHeight: 1.1
    letterSpacing: -0.4px
  display-md:
    fontFamily: "Inter"
    fontSize: 32px
    fontWeight: 600
    lineHeight: 1.15
    letterSpacing: -0.32px
  lead:
    fontFamily: "Inter"
    fontSize: 24px
    fontWeight: 400
    lineHeight: 1.33
    letterSpacing: 0px
  tagline:
    fontFamily: "Inter"
    fontSize: 20px
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: 0px
  body:
    fontFamily: "Inter"
    fontSize: 17px
    fontWeight: 400
    lineHeight: 1.44
    letterSpacing: -0.2px
  body-strong:
    fontFamily: "Inter"
    fontSize: 17px
    fontWeight: 600
    lineHeight: 1.44
    letterSpacing: -0.2px
  caption:
    fontFamily: "Inter"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.43
    letterSpacing: -0.1px
  caption-strong:
    fontFamily: "Inter"
    fontSize: 14px
    fontWeight: 600
    lineHeight: 1.29
    letterSpacing: -0.1px
  fine-print:
    fontFamily: "Inter"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 1.33
    letterSpacing: 0px
  code:
    fontFamily: "JetBrains Mono"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: 0px
rounded:
  none: 0px
  sm: 8px
  md: 12px
  lg: 18px
  pill: 9999px
spacing:
  xxs: 4px
  xs: 8px
  sm: 12px
  md: 16px
  lg: 24px
  xl: 32px
  xxl: 48px
  section: 80px
components:
  global-nav:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.white}"
    typography: "{typography.caption}"
    height: "48px"
  button-primary:
    backgroundColor: "{colors.partner-blue}"
    textColor: "{colors.white}"
    typography: "{typography.body}"
    rounded: "{rounded.pill}"
    padding: "11px 22px"
  button-secondary:
    backgroundColor: "transparent"
    textColor: "{colors.partner-blue}"
    borderColor: "{colors.partner-blue}"
    typography: "{typography.body}"
    rounded: "{rounded.pill}"
    padding: "11px 22px"
  button-secondary-on-dark:
    backgroundColor: "transparent"
    textColor: "{colors.partner-blue-light}"
    borderColor: "{colors.partner-blue-light}"
    typography: "{typography.body}"
    rounded: "{rounded.pill}"
    padding: "11px 22px"
  button-utility:
    backgroundColor: "{colors.graphite}"
    textColor: "{colors.white}"
    typography: "{typography.caption}"
    rounded: "{rounded.sm}"
    padding: "8px 16px"
  text-link:
    textColor: "{colors.partner-blue}"
    typography: "{typography.body}"
  text-link-on-dark:
    textColor: "{colors.partner-blue-light}"
    typography: "{typography.body}"
  tile-dark:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.white}"
    typography: "{typography.display-lg}"
    rounded: "{rounded.none}"
    padding: "80px"
  tile-graphite:
    backgroundColor: "{colors.graphite}"
    textColor: "{colors.white}"
    typography: "{typography.display-lg}"
    rounded: "{rounded.none}"
    padding: "80px"
  tile-light:
    backgroundColor: "{colors.white}"
    textColor: "{colors.graphite}"
    typography: "{typography.display-lg}"
    rounded: "{rounded.none}"
    padding: "80px"
  tile-paper:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.graphite}"
    typography: "{typography.display-lg}"
    rounded: "{rounded.none}"
    padding: "80px"
  card:
    backgroundColor: "{colors.white}"
    textColor: "{colors.graphite}"
    borderColor: "{colors.hairline}"
    typography: "{typography.body}"
    rounded: "{rounded.lg}"
    padding: "24px"
  card-on-dark:
    backgroundColor: "{colors.graphite}"
    textColor: "{colors.white}"
    borderColor: "{colors.hairline-dark}"
    typography: "{typography.body}"
    rounded: "{rounded.lg}"
    padding: "24px"
  input:
    backgroundColor: "{colors.white}"
    textColor: "{colors.graphite}"
    borderColor: "{colors.hairline}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "12px 16px"
    height: "44px"
  input-error:
    backgroundColor: "{colors.white}"
    textColor: "{colors.graphite}"
    borderColor: "{colors.alert-red}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "12px 16px"
    height: "44px"
  focus-ring:
    outlineColor: "{colors.partner-blue}"
    outlineWidth: "2px"
    outlineOffset: "2px"
  focus-ring-on-dark:
    outlineColor: "{colors.partner-blue-light}"
    outlineWidth: "2px"
    outlineOffset: "2px"
  footer:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.slate}"
    typography: "{typography.caption}"
    padding: "64px"
---
<!-- GENERATED FILE — do not edit DESIGN.md directly.
     Edit DESIGN_TEMPLATE.md or tokens/canzan.tokens.json, then run:
     node brand/generate-design.mjs -->

# Canzan

Source of truth for Canzan's brand. Tokens live in `tokens/canzan.tokens.json`
(W3C DTCG 2025.10). `DESIGN.md` is generated from `DESIGN_TEMPLATE.md` and the
token file by `generate-design.mjs`. Logo files live in `logos/`.

## Overview

Canzan is a round table: three partners, each with their own seat. The
interface works the same way. It is a quiet, dark room where the work is the
thing people look at, and the three seat colours appear only where they mean
something.

Pages are stacks of full-width tiles. Dark tiles (`primary`, `graphite`) and
light tiles (`white`, `paper`) take turns, and the change of colour is the
divider: no rules, no boxes, no gradients. Type is Inter, set tight at display
sizes and loose for reading. One colour, Partner Blue, marks everything a
person can click.

**Key characteristics:**

- Dark first. The primary logo is full colour on dark, so the hero, the nav
  and the first tile are dark. Light tiles alternate below.
- One accent. `partner-blue` on light surfaces and `partner-blue-light` on
  dark surfaces carry every link, button and focus ring. There is no second
  accent.
- The seats are the brand, not the UI. Red, yellow and blue appear in the
  logo and in product app icons. Do not use them as decoration.
- Two button shapes: the pill for actions and the small rounded rectangle for
  utility controls.
- One shadow in the whole system, and only under an image that rests on a
  tile.
- Inter 600 for headlines with tight tracking, Inter 400 at 17 px for body.

## Logo

The mark is a round table with three seats: red, yellow and blue. Red always
sits at the bottom. Small gaps in the ring around each seat show that every
partner has their own place.

### Which file to use

| Need | Use |
|---|---|
| Website header, documents, email signature | `logos/01-horizontal` |
| Square or centred layouts, posters, title slides | `logos/02-stacked` |
| Small spaces, watermarks, merch | `logos/03-mark` |
| Phone and desktop app icons | `logos/04-app-icon` |
| Browser tab | `logos/05-favicon` |
| Social profile pictures, link previews, header banners | `logos/06-social` |

### Colour versions

| Version | Use it on |
|---|---|
| **fullcolour-on-dark** | Black or dark backgrounds. White ring and wordmark, coloured seats. This is the primary logo. |
| **fullcolour-on-light** | White or light backgrounds. Black ring and wordmark, coloured seats. |
| **white** | One-colour white, for photos, dark single-colour print and embossing. |
| **black** | One-colour black, for fax, newspaper print, stamps and engraving. |

The horizontal, stacked and standalone-mark files have transparent backgrounds,
and the gaps around each seat are real cut-outs, so those logos work on any
colour. The app-icon, favicon and social files have black backgrounds. Use SVG
wherever you can; the PNGs are for tools that can't open SVG.

### Rules

- **Clear space:** a gap equal to one seat diameter on every side. The files already include this padding.
- **Minimum size:** 24 px for the mark alone, 96 px wide for the horizontal lockup.
- **Never:** recolour, stretch, rotate, add effects, move or remove a seat, or close the gaps in the ring.

### Product app icons

A Canzan product can have its own app icon, so that people can tell it apart
from the company icon in a tab bar or on a home screen. A product icon keeps
the full-colour mark and the app-icon corner unchanged. Only the tile colour
changes, and the product can add one white glyph in the open centre of the
ring.

The tile colour must be a product token from the colour table. Each seat must
have a contrast of 2.5:1 or more against the tile, so that no seat
disappears. Red, yellow, blue, white, and mid-tone or light green and teal
tiles fail this test.

| Product | Tile token | Glyph | Files |
|---|---|---|---|
| Canzan Lift | `lift-aubergine` | White chevron | `logos/07-product-icons/canzan-lift-app-icon.svg`, `canzan-lift-app-icon-512.png` |
| Canzan OpenLore | `lore-forest` | White open book | `logos/07-product-icons/canzan-openlore-app-icon.svg`, `canzan-openlore-app-icon-512.png` |

A product can use its tile token as an accent in its own interface, for
example on the navigation bar. Do not use the token for links, focus or
states: the company palette already covers them.

## Colour

Every text pairing below meets WCAG AA (4.5:1) unless it says otherwise.

### Brand and accent

- **Partner Blue** (`partner-blue`): the one interactive colour on light
  surfaces. Links, primary buttons, secondary button outlines and the focus
  ring. 5.57:1 on `white`, 5.11:1 on `paper`, and white text on it is 5.57:1.
- **Partner Blue Light** (`partner-blue-light`): the same role on dark
  surfaces, where Partner Blue is too dim for text (3.77:1 on black). 6.96:1
  on `primary`, 5.58:1 on `graphite`. Never use it on light surfaces.
- **Signal Red, Beacon Yellow** (`signal-red`, `beacon-yellow`): seat colours.
  They belong to the logo and the product icons. Yellow is 1.55:1 on white:
  never put it on a light surface as text or as a line.
- **Product tokens** (`lift-aubergine`, `lore-forest`): product app icon tiles
  and an optional nav accent inside that product. Nowhere else.

### Surface

- **Canzan Black** (`primary`): the default canvas. Hero, global nav, the
  first tile, video and screenshots shown edge to edge.
- **Graphite** (`graphite`): the second dark tile, where two dark tiles meet,
  and the fill of cards on a dark tile.
- **White** (`white`): the light tile, cards, inputs.
- **Paper** (`paper`): the second light tile, where two light tiles meet, and
  the footer. Just different enough from white to keep the rhythm.

### Text

- **On light:** `graphite` for headlines and body (16.8:1 on white). `slate`
  for secondary text (5.07:1 on white, 4.66:1 on paper).
- **On dark:** `white` for headlines and body. `silver` for secondary text
  (5.8:1 on primary, 4.65:1 on graphite). Silver is 3.62:1 on white: do not
  use it for text on a light surface.
- **Errors:** `alert-red` on light (5.65:1 on white), `alert-red-light` on
  dark (6.03:1 on graphite). Always pair the colour with an icon and words,
  never colour alone. Signal Red is a seat colour, not an error colour.

### Hairlines

- **Hairline** (`hairline`): 1 px borders on cards and inputs on light
  surfaces.
- **Hairline Dark** (`hairline-dark`): the same on dark surfaces.

Hairlines are decoration. Never use a hairline alone to show state; an error
border must come with the `alert-red` message.

### No gradients

There are no gradient tokens. Depth comes from the change between dark and
light tiles and from real images, not from CSS gradients.

| Token | Name | HEX | RGB |
|---|---|---|---|
| `primary` | Canzan Black | #000000 | 0, 0, 0 |
| `white` | White | #FFFFFF | 255, 255, 255 |
| `signal-red` | Signal Red | #E5332A | 229, 51, 42 |
| `beacon-yellow` | Beacon Yellow | #FFC800 | 255, 200, 0 |
| `partner-blue` | Partner Blue | #0066CC | 0, 102, 204 |
| `graphite` | Graphite | #1D1D1F | 29, 29, 31 |
| `silver` | Silver | #86868B | 134, 134, 139 |
| `lift-aubergine` | Lift Aubergine | #3B1749 | 59, 23, 73 |
| `lore-forest` | Lore Forest | #0B2E23 | 11, 46, 35 |
| `partner-blue-light` | Partner Blue Light | #2997FF | 41, 151, 255 |
| `paper` | Paper | #F5F5F7 | 245, 245, 247 |
| `slate` | Slate | #6E6E73 | 110, 110, 115 |
| `hairline` | Hairline | #D2D2D7 | 210, 210, 215 |
| `hairline-dark` | Hairline Dark | #424245 | 66, 66, 69 |
| `alert-red` | Alert Red | #C42B23 | 196, 43, 35 |
| `alert-red-light` | Alert Red Light | #FF6B61 | 255, 107, 97 |

## Typography

### Font family

- **Primary:** Inter (SIL Open Font License), for everything except code.
- **Mono:** JetBrains Mono (SIL Open Font License), for code, commands and identifiers.
- **Wordmark:** Inter Bold, lowercase, slightly tight tracking. It is converted
  to outlines in the logo files, so the font doesn't need to be installed.

CSS stack: `"Inter", system-ui, -apple-system, "Segoe UI", sans-serif` and
`"JetBrains Mono", ui-monospace, "SF Mono", Menlo, monospace`.

### Hierarchy

| Token | Font | Size | Weight | Line height | Letter spacing | Use |
|---|---|---|---|---|---|---|
| `display-xl` | Inter | 56px | 600 | 1.07 | -0.84px | Hero headline, one per page |
| `display-lg` | Inter | 40px | 600 | 1.1 | -0.4px | Tile headline |
| `display-md` | Inter | 32px | 600 | 1.15 | -0.32px | Section heading |
| `lead` | Inter | 24px | 400 | 1.33 | 0px | Tile subcopy, intro paragraph |
| `tagline` | Inter | 20px | 600 | 1.2 | 0px | Short line under a headline, sub-nav title |
| `body` | Inter | 17px | 400 | 1.44 | -0.2px | Default paragraph, button label |
| `body-strong` | Inter | 17px | 600 | 1.44 | -0.2px | Inline emphasis, card title |
| `caption` | Inter | 14px | 400 | 1.43 | -0.1px | Secondary text, nav links, utility buttons |
| `caption-strong` | Inter | 14px | 600 | 1.29 | -0.1px | Footer column heading, emphasised caption |
| `fine-print` | Inter | 12px | 400 | 1.33 | 0px | Legal line, footnotes |
| `code` | JetBrains Mono | 14px | 400 | 1.5 | 0px | Code, commands, identifiers |

### Principles

- **Tight at the top, loose for reading.** Display sizes have negative
  letter-spacing and line height 1.07 to 1.2. Body has 1.44. Never tighten
  tracking at 12 px or below.
- **Body is 17 px, not 16 px.** The extra pixel sets a reading pace, not a
  scanning pace.
- **Weights are 400, 600 and 700.** Headlines are 600. 700 is for the
  wordmark only. Do not use 500, 300 or below.
- **Lowercase belongs to the wordmark.** Headlines and buttons use sentence
  case. Do not use all caps with wide tracking for labels.
- **Numbers line up.** Use `font-variant-numeric: tabular-nums` in tables and
  prices.

## Layout

### Spacing

The base unit is 8 px. Use 4 px only inside a component, such as between an
icon and its label.

| Token | Value | Use |
|---|---|---|
| `xxs` | 4px | Icon to label |
| `xs` | 8px | Tight groups |
| `sm` | 12px | Input padding, chip gaps |
| `md` | 16px | Default gap |
| `lg` | 24px | Card padding, grid gutter |
| `xl` | 32px | Between groups in a tile |
| `xxl` | 48px | Tile padding on phones |
| `section` | 80px | Tile padding on desktop |

- Tiles stack with no gap between them; the colour change is the break.
- Tile padding is `section` on desktop and `xxl` on phones.
- Card padding and grid gutters are `lg`.

### Grid and container

- Text-heavy pages: content at most 980 px wide.
- Grids of cards: content at most 1440 px wide, 2 to 4 columns, `lg` gutters.
- Hero tiles: full width, one centred column.

### Whitespace

Space is the pedestal. Leave at least 64 px above a tile headline and 48 px
below the tile content. Nothing sits closer than 40 px to a hero image. The
footer is the one place that is dense on purpose, so that the whole site map
is visible at once.

## Elevation and depth

| Level | Treatment | Use |
|---|---|---|
| Flat | No shadow, no border | Tiles, global nav, footer, body sections |
| Hairline | 1 px `hairline` or `hairline-dark` border | Cards, inputs |
| Frosted | `paper` or `graphite` at 80 % with `backdrop-filter: saturate(180%) blur(20px)` | Sticky sub-nav and sticky action bars only |
| Image shadow | `box-shadow: 3px 5px 30px 0px rgba(0, 0, 0, 0.22)` | An image or screenshot resting on a tile |

There is exactly one shadow, and it gives weight to an image. Cards, buttons
and text never get a shadow. To show hierarchy, change the surface (dark tile
to light tile) before adding chrome.

## Shapes

| Token | Value | Use |
|---|---|---|
| `none` | 0px | Full-bleed tiles |
| `sm` | 8px | Utility buttons, inline images |
| `md` | 12px | Inputs, chips |
| `lg` | 18px | Cards |
| `pill` | 9999px | Primary and secondary buttons |

- Tiles are full width and square-cornered.
- Use `sm` for utility controls, `md` for inputs and chips, `lg` for cards and
  `pill` for action buttons. Do not invent values in between.
- The app-icon corner is its own ratio: 22.5 % of the icon width (rx 115.2 of
  512). Use it only for app icons, never for cards.
- Images inside cards use `sm`. Full-width images are square-cornered.

## Components

| Component | Properties |
|---|---|
| `global-nav` | backgroundColor: `{colors.primary}`; textColor: `{colors.white}`; typography: `{typography.caption}`; height: `48px` |
| `button-primary` | backgroundColor: `{colors.partner-blue}`; textColor: `{colors.white}`; typography: `{typography.body}`; rounded: `{rounded.pill}`; padding: `11px 22px` |
| `button-secondary` | backgroundColor: `transparent`; textColor: `{colors.partner-blue}`; borderColor: `{colors.partner-blue}`; typography: `{typography.body}`; rounded: `{rounded.pill}`; padding: `11px 22px` |
| `button-secondary-on-dark` | backgroundColor: `transparent`; textColor: `{colors.partner-blue-light}`; borderColor: `{colors.partner-blue-light}`; typography: `{typography.body}`; rounded: `{rounded.pill}`; padding: `11px 22px` |
| `button-utility` | backgroundColor: `{colors.graphite}`; textColor: `{colors.white}`; typography: `{typography.caption}`; rounded: `{rounded.sm}`; padding: `8px 16px` |
| `text-link` | textColor: `{colors.partner-blue}`; typography: `{typography.body}` |
| `text-link-on-dark` | textColor: `{colors.partner-blue-light}`; typography: `{typography.body}` |
| `tile-dark` | backgroundColor: `{colors.primary}`; textColor: `{colors.white}`; typography: `{typography.display-lg}`; rounded: `{rounded.none}`; padding: `80px` |
| `tile-graphite` | backgroundColor: `{colors.graphite}`; textColor: `{colors.white}`; typography: `{typography.display-lg}`; rounded: `{rounded.none}`; padding: `80px` |
| `tile-light` | backgroundColor: `{colors.white}`; textColor: `{colors.graphite}`; typography: `{typography.display-lg}`; rounded: `{rounded.none}`; padding: `80px` |
| `tile-paper` | backgroundColor: `{colors.paper}`; textColor: `{colors.graphite}`; typography: `{typography.display-lg}`; rounded: `{rounded.none}`; padding: `80px` |
| `card` | backgroundColor: `{colors.white}`; textColor: `{colors.graphite}`; borderColor: `{colors.hairline}`; typography: `{typography.body}`; rounded: `{rounded.lg}`; padding: `24px` |
| `card-on-dark` | backgroundColor: `{colors.graphite}`; textColor: `{colors.white}`; borderColor: `{colors.hairline-dark}`; typography: `{typography.body}`; rounded: `{rounded.lg}`; padding: `24px` |
| `input` | backgroundColor: `{colors.white}`; textColor: `{colors.graphite}`; borderColor: `{colors.hairline}`; typography: `{typography.body}`; rounded: `{rounded.md}`; padding: `12px 16px`; height: `44px` |
| `input-error` | backgroundColor: `{colors.white}`; textColor: `{colors.graphite}`; borderColor: `{colors.alert-red}`; typography: `{typography.body}`; rounded: `{rounded.md}`; padding: `12px 16px`; height: `44px` |
| `focus-ring` | outlineColor: `{colors.partner-blue}`; outlineWidth: `2px`; outlineOffset: `2px` |
| `focus-ring-on-dark` | outlineColor: `{colors.partner-blue-light}`; outlineWidth: `2px`; outlineOffset: `2px` |
| `footer` | backgroundColor: `{colors.paper}`; textColor: `{colors.slate}`; typography: `{typography.caption}`; padding: `64px` |

### Navigation

**`global-nav`**: a thin bar pinned to the top of every page, on `primary`.
The mark (24 px) on the left, links in `caption` about 20 px apart, and one
utility action on the right. It is the only place where the logo appears
small on every page.

A product can add a sticky sub-nav under it: the product name in `tagline` on
the left, links in `caption`, and one `button-primary` on the right, on the
frosted surface. A product can tint this sub-nav with its product token.

### Buttons

**`button-primary`**: Partner Blue pill with white `body` text. The pill shape
means "this does something". Press state: `transform: scale(0.97)`. Use one
per view, at most two side by side.

**`button-secondary`** and **`button-secondary-on-dark`**: transparent pill
with a 1 px outline in the accent for that surface. Use it next to a primary
button for the second action.

**`button-utility`**: Graphite, `sm` corners, `caption` text. For compact
controls such as Sign in, filters and toolbar actions.

**`text-link`** and **`text-link-on-dark`**: accent colour, underlined in body
text, not underlined in navigation.

Every interactive element shows **`focus-ring`** (or **`focus-ring-on-dark`**)
on `:focus-visible`. Never remove it. Touch targets are at least 44 × 44 px.

### Tiles and cards

**`tile-dark`**, **`tile-graphite`**, **`tile-light`**, **`tile-paper`**:
full-width bands with `section` padding. The content stack is the same in
each: headline in `display-lg`, one line in `lead`, up to two buttons, then an
image with the image shadow. Use `tile-graphite` or `tile-paper` only to
separate two tiles of the same tone.

**`card`** and **`card-on-dark`**: `lg` corners, a hairline border, `lg`
padding, no shadow. Title in `body-strong`, text in `body`, and one
`text-link`.

### Inputs

**`input`**: `md` corners, hairline border, `body` text, 44 px high. The label
sits above the field in `caption-strong`; placeholder text is never the label.

**`input-error`**: the border changes to `alert-red`, and a message in
`caption` with `alert-red` text and an icon appears under the field. Say what
went wrong and how to fix it.

### Footer

**`footer`**: on `paper`, text in `slate`. Column headings in
`caption-strong`, links in `caption`, legal line in `fine-print`. The
horizontal fullcolour-on-light logo sits at the top or the bottom, not both.

## Do's and don'ts

### Do

- Start a page dark (`primary`) and alternate dark and light tiles below.
- Use `partner-blue` (light) or `partner-blue-light` (dark) for every
  interactive element, and nothing else.
- Set headlines in `display-xl` or `display-lg`, body in `body`.
- Use the pill only for action buttons.
- Use the image shadow only under images that rest on a tile.
- Keep the seat colours inside the logo and the product icons.
- Check contrast for every new pairing: 4.5:1 for text, 3:1 for icons and
  control borders.

### Don't

- Don't add a second accent colour, and don't use a product token for links,
  focus or states.
- Don't use Signal Red for errors or Beacon Yellow for warnings; use
  `alert-red` and words.
- Don't put shadows on cards, buttons or text.
- Don't use gradients, glows or glass effects except the frosted sticky bar.
- Don't round full-width tiles.
- Don't use `partner-blue-light` or `silver` on light surfaces.
- Don't set body text below 1.44 line height or at weight 500.

## Responsive behaviour

| Token | Value | Use |
|---|---|---|
| `phone` | 640px | Below this: one column, hero at 34 px |
| `tablet` | 834px | Below this: nav collapses to the menu button |
| `desktop` | 1068px | Below this: hero drops to display-lg |
| `wide` | 1440px | Content width locks here |

- **Global nav:** below `tablet`, the links collapse into a menu button; the
  mark stays on the left.
- **Hero:** `display-xl` (56 px) becomes `display-lg` (40 px) below `desktop`,
  34 px below `phone`, and 28 px below 420 px.
- **Tiles:** padding drops from `section` to `xxl` below `phone`. Two-column
  tiles become one column below `tablet`.
- **Card grids:** 4 columns at `wide`, 3 below `desktop`, 2 below `tablet`, 1
  below `phone`.
- **Images:** use `srcset`, keep their aspect ratio, and load lazily except
  the hero.

## Website snippet

```html
<link rel="icon" href="/favicon.ico" sizes="any">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon-180.png">
<!-- Replace example.com with your site's hostname. og:image needs an absolute
     public URL, so publish the PNG at that URL first; a file in brand/ is not
     served at the website root. -->
<meta property="og:image" content="https://example.com/canzan-share-image-1200x630.png">
```
