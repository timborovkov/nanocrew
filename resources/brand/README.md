# The logo

A small n stands in the doorway of a big one, with the light on: a nano at work in a place of your own.

Everything here except the four drawings in `source/` is made by `bun run brand`, and so are `public/favicon.ico`, `public/icons/`, `resources/teams/{color,outline}.png` and `resources/js/lib/logo.ts`. To change something, edit a drawing or `build.ts` and run it again.

| File           | What it's for                                                     |
| -------------- | ----------------------------------------------------------------- |
| `logo`         | The mark beside the name. Use this one unless there's no room     |
| `logo-stacked` | The mark above the name, for square places                        |
| `mark`         | The mark alone, where the name is already near it                 |
| `wordmark`     | The name alone, where the mark is already near it                 |
| `social.png`   | The picture for links, 1280 x 640. Upload it in GitHub's settings |

Each SVG comes in four versions. On light grounds the light falls through the doorway. `-on-dark` has it on in the small n, because a yellow doorway would run into the pale big n. `-black` and `-white` are one colour, for where only pure black or white will do.

- Leave room around it, at least a quarter of the mark's height.
- At small sizes, make the mark 16, 32 or 48 pixels high, so that its edges stay sharp. Below 24 pixels, use it alone.
- The big n is `#15171a`, and `#f1f2f4` on dark, like the text in the app. The light is `#ffc72e`. Icons are plain, because they're too small for it.
- Don't redraw it, turn it, or put a face in it. The faces belong to the nanos.

The name is written Nanocrew, with one capital, and `nanocrew` only in commands and code. Its letters are outlines of [Host Grotesk](https://github.com/Element-Type/HostGrotesk) at weight 680. That typeface has the [SIL Open Font License 1.1](https://openfontlicense.org), which allows this.
