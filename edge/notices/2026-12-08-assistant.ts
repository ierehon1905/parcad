/** 8 December 2026: ParCAD web gets a built-in assistant, which sends what a person types into it to a model provider. */
import type { Notice } from "../src/mail";

const NOTICE = "https://mcp.parcad.dev/privacy";
const signature = "Leon Minasian\nParCAD";

/** For an account that holds a part: what the tab is, then what it sends. */
export const used: Notice = {
  subject: "ParCAD web has a built-in assistant now",
  preview: "Describe a part and it is built in your account. Here is what it sends, and to whom.",
  heading: "A built-in assistant in ParCAD web",
  lead: [
    "Open ParCAD web and pick the Assistant tab. Describe a part, or a change to the one you have open, and a model builds it in your account.",
    "It is free, with a weekly allowance.",
  ],
  action: { label: "Open ParCAD web", href: "https://parcad.dev/app/" },
  detail: {
    heading: "What it changes for your data",
    points: [
      "What you type there, with the scripts and measurements of the parts the assistant reads and builds for it, goes to Anthropic (USA), whose model writes the part. Anthropic gets an id for your account, so that it can tell one account's requests from another's, and nothing else about you: not your email address.",
      "A request stays in our server's memory for about an hour and is never written to disk or to a log. We keep how much model use your account has had this week, as a sum of money, and that id.",
      "If you never open the tab, nothing is sent. Your own AI client connected to ParCAD works as before.",
      "Where Anthropic does not offer its service, the tab is not available and nothing is sent.",
    ],
  },
  closing: [
    `The full notice is at [mcp.parcad.dev/privacy](${NOTICE}). To delete your account or ask anything, reply to this email.`,
    "You are getting this once, because you have an account on the hosted ParCAD and its privacy notice changed today.",
  ],
  signature,
};

/** For an account that signed in and built nothing: the change, in two sentences. */
export const quiet: Notice = {
  subject: "ParCAD's privacy notice changed",
  preview: "One addition: a built-in assistant, which sends what you type into it to Anthropic.",
  heading: "Our privacy notice changed",
  lead: [
    "ParCAD web has a built-in assistant now. What you type into it goes to Anthropic (USA), whose model builds the part.",
    "If you do not use it, nothing changes for you.",
  ],
  closing: [
    `The full notice is at [mcp.parcad.dev/privacy](${NOTICE}). To delete your account or ask anything, reply to this email.`,
    "You are getting this once, because you have an account on the hosted ParCAD.",
  ],
  signature,
};
