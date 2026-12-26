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

| Ending             | Light on | What it's for                                                               |
| ------------------ | -------- | --------------------------------------------------------------------------- |
| none, `-on-dark`   | Yes      | Light grounds and dark ones. Use these unless there's a reason not to       |
| `-on-yellow`       | In white | Yellow grounds, where a yellow light would be gone                          |
| `-ink`, `-paper`   | No       | On a nano's colour, and beside a nano's own colour in the app               |
| `-black`, `-white` | No       | Where only pure black or white will do, like a stamp or another app's badge |

The wordmark has no light in it, so it has no `-on-yellow`, `-ink` and `-paper`.

- Leave room around it, at least a quarter of the mark's height.
- At small sizes, make the mark 16, 32 or 48 pixels high, so that its edges stay sharp. Below 24 pixels, use it alone.
- The big n is `#15171a`, and `#f1f2f4` on dark, like the text in the app. The light is `#ffc72e`, and the small n in front of it is always `#15171a`.
- On yellow the light is white, and only there.
- Don't redraw it, turn it, or put a face in it. The faces belong to the nanos.

The name is written Nanocrew, with one capital, and `nanocrew` only in commands and code. Its letters are outlines of [Host Grotesk](https://github.com/Element-Type/HostGrotesk) at weight 680. That typeface has the [SIL Open Font License 1.1](https://openfontlicense.org), which allows this.
