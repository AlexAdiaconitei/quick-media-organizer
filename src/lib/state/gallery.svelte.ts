import { invokeLogged } from "../errorReporter";
import type { QueueItems } from "../types";
import { MediaBrowser } from "./mediaBrowser.svelte";
import type { Notices } from "./notices.svelte";
import type { Workspace } from "./workspace.svelte";

/// The open folder as a grid. Its order and its filters are only a way of
/// looking at it: the queue of the review keeps its own.
export class Gallery {
  readonly browser = new MediaBrowser({ remember: true });
  /// False until the files of this folder are there.
  loaded = $state(false);

  #workspace: Workspace;
  #notices: Notices;
  #folder: string | null = null;
  /// The file under review the last time the grid was opened.
  #reviewed: string | null = null;
  #tickets = 0;

  constructor(workspace: Workspace, notices: Notices) {
    this.#workspace = workspace;
    this.#notices = notices;
  }

  /// Starts on the file under review, or where the grid was left if the review
  /// has not moved since.
  enter() {
    const { browser } = this;
    const { folder_path, item } = this.#workspace.data;
    if (this.#folder !== folder_path) {
      this.#folder = folder_path ?? null;
      this.#reviewed = null;
      this.loaded = false;
      browser.show([]);
      browser.clearFilters();
    }
    if (item && item.id !== this.#reviewed) {
      this.#reviewed = item.id;
      browser.clearSelection();
      browser.cursor = item.id;
      browser.anchor = null;
    }
  }

  /// Whenever something may have changed in the folder.
  async refresh() {
    const ticket = ++this.#tickets;
    const folder = this.#workspace.data.folder_path;
    try {
      const { items, processed } = await invokeLogged<QueueItems>("list_queue_items");
      if (ticket !== this.#tickets || folder !== this.#workspace.data.folder_path) return;
      const { cursor } = this.browser;
      this.browser.show(items, { processed });
      if (!this.loaded && cursor === null) {
        this.browser.cursor = this.#workspace.data.item?.id ?? null;
      }
      this.loaded = true;
    } catch (error) {
      this.#notices.fail(error);
    }
  }
}
