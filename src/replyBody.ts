import { collectBody, plainToHtml, prepareReplyHtml } from "./composeHtml";

type Source = {
  sender: string;
  stamp: number;
  subject: string;
};
type Detail = {
  to: string[];
  cc: string[];
  text: string | null;
  html: string | null;
  attachments: { cid: string | null; image: boolean; src: string | null }[];
};

export async function replyQuote(
  row: Source,
  detail: Detail,
  preview: (index: number) => Promise<string>,
) {
  const sent = new Intl.DateTimeFormat("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "numeric",
    minute: "2-digit",
    timeZoneName: "longOffset",
  }).format(new Date(row.stamp * 1000));
  const fields = [
    ["From", row.sender],
    ["Sent", sent],
    ["To", detail.to.join(", ")],
    ["Cc", detail.cc.join(", ")],
    ["Subject", row.subject],
  ].filter(([, value]) => value);
  const header = fields.map(([key, value]) => key + ": " + value).join("\n");
  const text = header + "\n\n" + (detail.text || "");
  const htmlHeader =
    '<hr style="border:0;border-top:1px solid #aabfe3;margin:12px 0"><p>' +
    fields
      .map(
        ([key, value]) => "<strong>" + key + ":</strong> " + plainToHtml(value),
      )
      .join("<br>") +
    "</p><p></p>";
  if (!detail.html)
    return { text, html: htmlHeader + plainToHtml(detail.text || "") };
  const images = await Promise.all(
    detail.attachments.map(async (a, index) => {
      if (!a.cid || !a.image) return { cid: null, src: null };
      return { cid: a.cid, src: a.src || (await preview(index)) };
    }),
  );
  const quoted = prepareReplyHtml(detail.html, images);
  const html =
    htmlHeader +
    (quoted
      ? `<blockquote style="margin:0 0 0 12px;padding-left:12px;border-left:3px solid #ced8e6">${quoted}</blockquote>`
      : plainToHtml(detail.text || ""));
  return { text, html };
}

export type ReplyRequest = {
  key: string;
  row: Source & { id: number };
  detail: Detail;
  text: string;
};

export async function replyBody(
  request: ReplyRequest,
  preview: (index: number) => Promise<string>,
) {
  const quote = await replyQuote(request.row, request.detail, preview);
  // Keep data URLs for the editable draft. MIME uses fresh Content-IDs instead.
  const editorHtml =
    "<p>" + plainToHtml(request.text) + "</p><p></p>" + quote.html;
  return {
    editorHtml,
    ...collectBody(editorHtml, request.text + "\n\n" + quote.text),
  };
}
