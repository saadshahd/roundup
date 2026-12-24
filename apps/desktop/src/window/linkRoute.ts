import { linkCopy } from "./copy";
import { projectKeyOf } from "../projectLink";
import type { AppSeam } from "../app/seam";

export const keyOfPath = async (path: string): Promise<string> => {
  const digest = new Uint8Array(await crypto.subtle.digest(linkCopy.keyDigest, new TextEncoder().encode(path)));

  return `${path.split("/").findLast(Boolean) ?? "root"}-${Array.from(digest.slice(0, 8), byte => byte.toString(16).padStart(2, "0")).join("")}`;
};

export const isPlaceLink = (url: string) => /^roundup:\/\/(shelf|settings)\//.test(url);

export const isProjectLink = (url: string) => /^roundup:\/\/project\/?\?/.test(url);

export const inProject = async (app: AppSeam, url: string): Promise<string> => {
  const link = URL.canParse(url) ? new URL(url) : null;

  if (!link || link.protocol !== "roundup:" || link.hostname === "deliverable" || link.searchParams.has("project")) return url;

  link.searchParams.set("project", await projectKeyOf(app));

  return link.toString();
};
