import { invokeLogged } from "../errorReporter";
import { format, translate } from "../i18n";
import type { AlbumStorage, FreedSpace, StorageOverview, StoredFile } from "../types";
import { formatBytes } from "../utils";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import { thumbnails } from "./thumbnails.svelte";
import type { Workspace } from "./workspace.svelte";

const paths = (files: StoredFile[]) => files.map((file) => file.path);

export const totalBytes = (files: StoredFile[]) =>
  files.reduce((total, file) => total + file.bytes, 0);

/// What the app stores, for the Storage section of the options. Finding out
/// goes through every album, so it waits until the section is opened.
export class StoredFiles {
  overview = $state.raw<StorageOverview | null>(null);
  expanded = $state(false);
  busy = $state(false);
  failed = $state(false);

  #workspace: Workspace;
  #preferences: Preferences;
  #notices: Notices;

  constructor(workspace: Workspace, preferences: Preferences, notices: Notices) {
    this.#workspace = workspace;
    this.#preferences = preferences;
    this.#notices = notices;
  }

  forget() {
    this.overview = null;
    this.expanded = false;
    this.failed = false;
  }

  toggle = async () => {
    this.expanded = !this.expanded;
    if (this.expanded && !this.overview) await this.reload();
  };

  /// Only measures.
  reload = () => this.#run(async () => {});

  clearCache = () =>
    this.#run(async () => {
      const bytes = await invokeLogged<number>("clear_cache");
      thumbnails.askAgain();
      this.#say("storagePanel.cacheCleared", { size: formatBytes(bytes) });
    });

  askToDelete = (album: AlbumStorage) => {
    const { orphans } = album;
    this.#notices.confirm = {
      message: format(this.#preferences.locale, "storagePanel.confirmDelete", {
        count: orphans.length,
        size: formatBytes(totalBytes(orphans)),
        album: album.name,
      }),
      confirmLabel: translate(this.#preferences.locale, "storagePanel.confirmDeleteYes"),
      careful: true,
      onConfirm: () => {
        this.#notices.confirm = null;
        void this.#delete(orphans);
      },
    };
  };

  recover = (album: AlbumStorage) =>
    this.#run(async () => {
      const wanted = album.interrupted.length;
      const count = await invokeLogged<number>("recover_originals", {
        paths: paths(album.interrupted),
      });
      if (this.#workspace.data.folder_path) await this.#workspace.refresh();
      if (count < wanted) {
        this.#say("storagePanel.recoveredSome", { count, left: wanted - count }, true);
      } else {
        this.#say("storagePanel.recovered", { count });
      }
    });

  #delete(files: StoredFile[]) {
    return this.#run(async () => {
      const freed = await invokeLogged<FreedSpace>("delete_orphan_backups", {
        paths: paths(files),
      });
      const values = { count: freed.count, size: formatBytes(freed.bytes), left: freed.kept };
      if (freed.kept > 0) this.#say("storagePanel.deletedSome", values, true);
      else this.#say("storagePanel.deleted", values);
    });
  }

  #say(key: string, values: Record<string, string | number>, isError = false) {
    const text = format(this.#preferences.locale, key, values);
    if (isError) this.#notices.problem(text);
    else this.#notices.show(text, 6000);
  }

  /// One at a time. Whatever it did, the figures are read again.
  async #run(action: () => Promise<void>) {
    if (this.busy) return;
    this.busy = true;
    this.failed = false;
    try {
      try {
        await action();
      } finally {
        this.overview = await invokeLogged<StorageOverview>("get_storage_overview");
      }
    } catch (error) {
      this.failed = !this.overview;
      this.#notices.fail(error);
    } finally {
      this.busy = false;
    }
  }
}
