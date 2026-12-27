# Sharing a part by link: what was decided, and why

Built on 2026-12-27 from a mockup of the day before. How it is run is in
docs/HOSTING.md, "Shared parts"; the code starts at
`crates/parcad-host/src/shared.rs`. Names of interface terms are those of Ilya
Birman's reference (https://ilyabirman.ru/reference/).

## The owner's side

- **What people will be able to do is said before the press.** "Anyone with a
  public link can view it, download it and copy it with its script." The first
  mockup said it afterwards, when the link was already copied (Сценарий,
  Обратная связь). A link is made and copied by one press, and none is made by
  only opening the panel.
- **The button in the title bar says whether the part is shared** (`share`,
  `shared`, `shared •` when the link shows an older version), so nobody has to
  open a panel to find out (Индикатор).
- **A link shows the version that was shared.** A later save stays private until
  "Update what the link shows": people who were sent a part must not see it
  half changed, and an owner must not publish by pressing Save.
- **"Stop sharing" asks nothing**, because sharing again brings the same link
  back (Подтверждение, Обратимость). Its panel then says what the people with
  the link see.
- **"Let search engines show it" is off at first** and is a switch with its words
  beside it. A link is sent to someone; being found by strangers is another
  decision.
- **Shipped examples, a parcad on one's own computer and a visitor signed out
  have no button**: there is nothing of theirs on a server to share.

## The page

- **The part, its measured size, its files, a copy.** Nothing else is known by
  measurement of every part. The mockup's "Thinnest wall 1.6 mm" was a comment in
  a script, so it is gone.
- **"Download for 3D printing" is the 3MF.** STL and STEP stand under it by name.
  A surface has no inside to print, so its page offers STEP alone.
- **Nothing lies over the part.** It turns a little as it opens, which says that
  it can be turned (Аффорданс), and keeps still for a reader who asked for less
  motion.
- **A finger on the part turns it, a finger on the words scrolls** (Конфликт
  жестов). The part and its files are laid out to fit one phone screen, so nobody
  has to scroll past the part to reach them.
- **"Make my own version" says that it needs a sign-in before it is pressed.**
  Viewing and downloading need none.
- **The script is not shown.** Comments may be private or written for the
  assistant, an owner who shared from a chat may never have seen them, and a
  script does not help a visitor decide whether the part is what they need. A
  copy has it, and the owner's panel says so.
- **No author, and no way to one.** The page does not say whose it is, and
  neither do its files.
- A part with variants is shown as the one it opens as, and the page names it.

## The link

- Twelve characters of an alphabet of 31, 59 random bits, after the part's
  name: `parcad.dev/p/twisted-vase-7hq2mk9xw4dn`. Only the twelve are read, so a
  part renamed later keeps its links.
- It does not expire, and neither does a part that is shared. Deleting the part
  closes the link for good, and a new part of the same name gets a new one.
- 30 shared parts per account. Closing a link or hiding its page builds nothing, so
  an account that has used up its builds can still do both.
- A part that stops being shared has its 30 days of being unused start again.
- A part that imports another saved part, or lays text out in a font file of its
  owner's, is shown and downloaded but not copied: those were not shared. The
  owner is told which file it is, and the visitor is told nothing.

## A stranger's script

A copy puts someone else's script into an account, and ParCAD web used to run
scripts in the page, which holds the account's sign-in. So a page that is signed
in runs every script apart from itself (`app/src/part-apart.ts`): in a worker, in
a frame with an origin of its own and a policy that loads and sends nothing. A
script there finds no storage, no page and no network. One part gets one frame,
so a script never sees the source of the next part. A loop that never ends is
stopped after 30 s, where it used to hang the tab.

On the server a script runs in the same sandbox as any other
(`crates/parcad-host/src/script.rs`), and a page of a shared part runs none: it is
drawn from files made when the part was shared. The text a stranger wrote and a
visitor sees is the title, which is escaped, stripped of invisible and
direction-turning characters and cut to 80.

Whoever arrives with a copy is told what to do with it: the line under its name
leads to ParCAD in Claude and in ChatGPT, where a change is asked for in words.

## In a chat

`share_part` makes, updates and stops a link, and acts when the user asks to
share. Its reply says what anyone with the link can do, for the assistant to
pass on. Asked about search alone it leaves the version on the page as it was.
It lists what the part's own checks and the print check find wrong. A part that
fails them is shared all the same: people also share what is half done.

## Reports

"Report this part" is a form with no script: a reason, what is wrong, and a
contact if an answer is wanted. The edge sends it to the developer's chat with
the command that takes the part down. Thirty an hour are taken from everyone
together, and no address of a visitor is kept to count them.

## Left for later

- **Counting how often a page is opened or a file is downloaded.** It would say
  whether sharing brings people. The privacy notice does not allow it today.
- **A visitor's own size of a part**, for a part whose script has variants or
  parameters.
- **Sharing from ParCAD web signed out**, which would have to begin with a sign-in.
