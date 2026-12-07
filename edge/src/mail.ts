/** The email that carries a sign-in code, in the sign-in pages' look (pages.ts). */

const SANS = `Geist,-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif`;
const MONO = `'Geist Mono',ui-monospace,SFMono-Regular,Menlo,Consolas,monospace`;

export interface CodeMail {
  subject: string;
  text: string;
  html: string;
}

/**
 * Phones and Gmail find a code by guesswork, no markup exists for it: "code" stands right before the
 * digits, the digits stand alone, and no other number comes between. Styles are inline and the layout
 * is a table: mail clients drop most of a stylesheet.
 */
export function codeMail(code: string, host: string): CodeMail {
  const cell = (style: string, body: string) => `<tr><td style="${style}">${body}</td></tr>`;
  return {
    subject: `${code} is your ParCAD sign-in code`,
    text: `Your ParCAD sign-in code is:\n\n${code}\n\nType it on the sign-in page. It works for 10 minutes.\nIf you did not ask for it, ignore this email.`,
    html: `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<meta name="supported-color-schemes" content="dark">
<title>Your ParCAD sign-in code</title>
</head>
<body style="margin:0;padding:0;background:#000000">
<div style="display:none;max-height:0;overflow:hidden">Your ParCAD sign-in code is ${code}. It works for 10 minutes.</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" bgcolor="#000000" style="background:#000000">
<tr><td align="center" style="padding:40px 16px">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" bgcolor="#0a0b0d" style="max-width:380px;background:#0a0b0d;border:1px solid #232427;text-align:left;font-family:${SANS};color:#eef1f5">
${cell(
  "padding:28px 28px 0",
  `<table role="presentation" cellpadding="0" cellspacing="0"><tr>
<td style="padding-right:10px"><img src="${host}/favicon-96.png" width="32" height="32" alt="" style="display:block;border:0"></td>
<td style="font:500 15px/32px ${SANS};letter-spacing:-0.025em;color:#eef1f5">ParCAD</td>
</tr></table>`,
)}
${cell(`padding:20px 28px 0;font:500 19px/1.4 ${SANS};color:#eef1f5`, "Your sign-in code")}
${cell(
  "padding:16px 28px 0",
  `<table role="presentation" width="100%" cellpadding="0" cellspacing="0"><tr><td align="center" bgcolor="#16181c" style="background:#16181c;border:1px solid #333538;padding:16px 0 16px 8px;font:500 30px/36px ${MONO};letter-spacing:8px;color:#eef1f5">${code}</td></tr></table>`,
)}
${cell(`padding:16px 28px 0;font:400 15px/1.55 ${SANS};color:#9aa2af`, "Type it on the sign-in page. It works for&nbsp;10&nbsp;minutes.")}
${cell(`padding:16px 28px 28px;font:400 13px/1.55 ${SANS};color:#9aa2af`, "If you did not ask for it, ignore this email.")}
</table>
</td></tr>
</table>
</body>
</html>`,
  };
}
