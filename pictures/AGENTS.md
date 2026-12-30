# Drawing a picture for the library

The library holds drawings of physical things people keep at home: tools, kitchenware, cables,
garden and sports gear. No emoji, faces, people, flags, arrows, symbols or brand logos. A toy
animal may keep the eyes and nose it has, such as a teddy bear.

Every drawing looks like one hand made it. Read `hammer`, `pliers`, `scraper` and `screwdriver` in
`drawings/` first, then start the new one from the closest of them.

## The file

- One SVG, `drawings/<id>.svg`. The id is the thing's English name in lower-case letters, digits
  and hyphens, at most 64 characters, such as `tape-measure`. An id is never renamed or removed once
  released, since items refer to names, and names to drawings. To improve a drawing, change the
  file and keep its id.
- `viewBox="0 0 128 128"`, at most 2 KB.
- Only `rect`, `path`, `circle`, `ellipse` and `g`: no text, images, gradients, filters, shadows,
  scripts, styles or links to anything outside the file.
- A shape has only its geometry (`d`, `x`, `y`, `width`, `height`, `rx`, `ry`, `cx`, `cy`, `r`)
  and `fill`. The frame's attributes are as shown below, and nothing else has any: no event
  handlers, `style`, `opacity` or other stroke.

It has this frame, with the shapes inside the inner `g`:

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <g stroke="#16161d" stroke-width="3" stroke-linejoin="round" stroke-linecap="round">
    <g transform="rotate(45 64 64)">
    </g>
  </g>
</svg>
```

It has no background: the app puts a grey tile behind a drawing in dark mode, so check a new one on
both `#ffffff` and `#6f6e77`.

The angle of the inner `g` is 35 to 45, or -45 to -35, around `64 64`. A thing that stays upright
has no `rotate`. Where the thing is not centred, put `translate(x y)` first in the `transform`.

## The look

- Flat colour with one dark outline on every shape, seen straight on from whichever side is most
  recognisable: no perspective or 3D.
- A cable, hose, handle or frame is a filled band, so that it has the outline every shape has.
- The fewest shapes that make the thing recognisable at 40 pixels: usually 3 to 8. Leave out
  screws, texture and small print, unless the thing is hard to recognise without them, such as the
  pivot of pliers.
- A detail line inside a shape has `fill="none"`. A hole is filled with the colour for holes.
- The longer side of the thing is 80 to 112 units, outline included, and centred. After tilting, it
  is still at least 8 units from every edge.
- A long thing is tilted 35 to 45 degrees to fill the square. A thing with a natural way of
  standing, such as a kettle or pliers, stays upright.

## Colours

Use these only. At most one strong colour, on a main part; a second only if the real thing has one.

| Use | Colour |
| --- | --- |
| Outline | `#16161d` |
| Holes | `#f1f0fa` |
| Metal, light to dark | `#c9ced6`, `#aab1bc`, `#8a919c` |
| Rubber, black plastic | `#3a3f4a` |
| Wood, cardboard | `#c98a4b` |
| White plastic, paper, ceramic, glass | `#ffffff` |
| Strong colours | `#d94f3d` red, `#f2a20c` yellow, `#2f6fb2` blue, `#3f8f5b` green, `#7c5ce6` purple |

## The index

Each entry in `index.json` is the name of a thing, and names can share a drawing. Keep them in order
of id:

```json
{ "id": "mallet", "name": "Mallet", "category": "Hand tools", "words": ["rubber"], "drawing": "hammer" },
{ "id": "tape-measure", "name": "Tape measure", "category": "Hand tools", "words": ["ruler", "measuring"] }
```

`drawing` is the id of the drawing the name shows, left out when the name has its own. Give a name
its own drawing only where the shared one would mislead: add the file and remove `drawing`.

`words` are what else someone might type to find it, in lower case; the name is searched too. The
category is one of: Hand tools, Power tools, Kitchen, Cables and electronics, Garden, Cleaning,
Sports and camping, Storage, Furniture and decor, Office, Music and hobbies. Add a new one only for
at least five things.

## Check it

Open the SVG in a browser at 200 and at 40 pixels wide. Someone who is not told the name should
recognise it at both, and it should not look out of place beside the four reference drawings.

Draw it yourself: do not trace or copy another icon set or a product photo, so that every drawing
can be released under this repository's license.
