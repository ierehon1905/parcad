/** The emails the hosted service sends, in the sign-in pages' look (pages.ts): a sign-in code, and a notice to account holders. */

const SANS = `Geist,-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif`;
const MONO = `'Geist Mono',ui-monospace,SFMono-Regular,Menlo,Consolas,monospace`;
const INK = "#eef1f5";
const DIM = "#9aa2af";
const ACCENT = "#6ea8fe";

export interface Mail {
  subject: string;
  text: string;
  html: string;
}
export type CodeMail = Mail;

const cell = (style: string, body: string) => `<tr><td style="${style}">${body}</td></tr>`;

/** Styles are inline and the layout is a table: mail clients drop most of a stylesheet. */
function frame(title: string, preview: string, width: number, host: string, rows: string[]): string {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<meta name="supported-color-schemes" content="dark">
<title>${title}</title>
</head>
<body style="margin:0;padding:0;background:#000000">
<div style="display:none;max-height:0;overflow:hidden">${preview}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" bgcolor="#000000" style="background:#000000">
<tr><td align="center" style="padding:40px 16px">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" bgcolor="#0a0b0d" style="max-width:${width}px;background:#0a0b0d;border:1px solid #232427;text-align:left;font-family:${SANS};color:${INK}">
${cell(
  "padding:28px 28px 0",
  `<table role="presentation" cellpadding="0" cellspacing="0"><tr>
<td style="padding-right:10px"><img src="${host}/favicon-96.png" width="32" height="32" alt="" style="display:block;border:0"></td>
<td style="font:500 15px/32px ${SANS};letter-spacing:-0.025em;color:${INK}">ParCAD</td>
</tr></table>`,
)}
${rows.join("\n")}
</table>
</td></tr>
</table>
</body>
</html>`;
}

/**
 * Phones and Gmail find a code by guesswork, no markup exists for it: "code" stands right before the
 * digits, the digits stand alone, and no other number comes between.
 */
export function codeMail(code: string, host: string): Mail {
  return {
    subject: `${code} is your ParCAD sign-in code`,
    text: `Your ParCAD sign-in code is:\n\n${code}\n\nType it on the sign-in page. It works for 10 minutes.\nIf you did not ask for it, ignore this email.`,
    html: frame("Your ParCAD sign-in code", `Your ParCAD sign-in code is ${code}. It works for 10 minutes.`, 380, host, [
      cell(`padding:20px 28px 0;font:500 19px/1.4 ${SANS};color:${INK}`, "Your sign-in code"),
      cell(
        "padding:16px 28px 0",
        `<table role="presentation" width="100%" cellpadding="0" cellspacing="0"><tr><td align="center" bgcolor="#16181c" style="background:#16181c;border:1px solid #333538;padding:16px 0 16px 8px;font:500 30px/36px ${MONO};letter-spacing:8px;color:${INK}">${code}</td></tr></table>`,
      ),
      cell(`padding:16px 28px 0;font:400 15px/1.55 ${SANS};color:${DIM}`, "Type it on the sign-in page. It works for&nbsp;10&nbsp;minutes."),
      cell(`padding:16px 28px 28px;font:400 13px/1.55 ${SANS};color:${DIM}`, "If you did not ask for it, ignore this email."),
    ]),
  };
}

/**
 * What account holders are told before a change to how their data is used, as `/privacy` promises.
 * A sentence may carry links as `[words](https://…)`.
 */
export interface Notice {
  subject: string;
  /** What an inbox shows beside the subject. */
  preview: string;
  heading: string;
  /** The paragraphs under the heading. */
  lead: string[];
  /** The one thing to press, for a notice that offers something. */
  action?: { label: string; href: string };
  /** A second heading over its points, for a notice with detail. */
  detail?: { heading: string; points: string[] };
  /** The small print: where the full notice is, and how to answer. */
  closing: string[];
  signature: string;
}

const LINK = /\[([^\]]+)\]\((https:\/\/[^)\s]+)\)/g;
const escaped = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const marked = (sentence: string) => escaped(sentence).replace(LINK, `<a href="$2" style="color:${ACCENT};text-underline-offset:3px">$1</a>`);
const plain = (sentence: string) => sentence.replace(LINK, "$1 ($2)");

export function noticeMail(notice: Notice, host: string): Mail {
  const text = [
    notice.heading,
    ...notice.lead.map(plain),
    ...(notice.action ? [`${notice.action.label}: ${notice.action.href}`] : []),
    ...(notice.detail ? [notice.detail.heading, notice.detail.points.map((point) => `- ${plain(point)}`).join("\n")] : []),
    ...notice.closing.map(plain),
    notice.signature,
  ].join("\n\n");
  const rows = [
    cell(`padding:20px 28px 0;font:500 19px/1.4 ${SANS};color:${INK}`, escaped(notice.heading)),
    ...notice.lead.map((paragraph) => cell(`padding:12px 28px 0;font:400 15px/1.55 ${SANS};color:${DIM}`, marked(paragraph))),
  ];
  if (notice.action) {
    rows.push(
      cell(
        "padding:20px 28px 0",
        `<table role="presentation" cellpadding="0" cellspacing="0"><tr><td align="center" bgcolor="${ACCENT}" style="background:${ACCENT}"><a href="${escaped(notice.action.href)}" style="display:block;padding:0 20px;font:400 11.5px/36px ${MONO};letter-spacing:0.05em;text-transform:uppercase;text-decoration:none;color:#000000">${escaped(notice.action.label)}</a></td></tr></table>`,
      ),
    );
  }
  if (notice.detail) {
    rows.push(
      cell(`padding:28px 28px 0;font:500 15px/1.55 ${SANS};color:${INK}`, escaped(notice.detail.heading)),
      cell(
        "padding:6px 28px 0",
        `<ul style="margin:0;padding:0 0 0 18px;font:400 15px/1.55 ${SANS};color:${DIM}">${notice.detail.points.map((point) => `<li style="margin:0 0 8px">${marked(point)}</li>`).join("")}</ul>`,
      ),
    );
  }
  rows.push(
    ...notice.closing.map((paragraph, at) => cell(`padding:${at === 0 ? 20 : 8}px 28px 0;font:400 13px/1.55 ${SANS};color:${DIM}`, marked(paragraph))),
    cell(`padding:20px 28px 28px;font:400 13px/1.55 ${SANS};color:${DIM}`, escaped(notice.signature).replace(/\n/g, "<br>")),
  );
  return { subject: notice.subject, text, html: frame(escaped(notice.subject), escaped(notice.preview), 460, host, rows) };
}
