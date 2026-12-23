import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { useAuth } from "../app/AuthProvider";
import { usePreferences } from "../app/PreferencesProvider";
import { useToast } from "../app/ToastProvider";
import { Icon } from "./Icon";
import { deleteConnection } from "../lib/api";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "request_failed";
}

export function DeleteConnectionDialog({
  connection,
}: {
  connection: { id: string; name: string };
}) {
  const { csrfToken, user } = useAuth();
  const { t } = usePreferences();
  const { notify } = useToast();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [confirmation, setConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!user?.permissions.includes("connections.delete")) {
    return null;
  }

  function close() {
    setOpen(false);
    setConfirmation("");
    setError(null);
  }

  async function remove() {
    setBusy(true);
    setError(null);
    try {
      await deleteConnection(connection.id, csrfToken);
      await queryClient.invalidateQueries({ queryKey: ["connections"] });
      close();
      notify(t("deleteSucceeded"), "success");
      navigate("/connections");
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="lb-btn lb-btn-danger"
      >
        <Icon name="trash" className="size-4" />
        {t("deleteList")}
      </button>
      {open ? (
        <div className="fixed inset-0 z-50 flex items-start justify-center overflow-y-auto bg-black/60 p-4">
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="delete-list-title"
            className="lb-card my-8 w-full max-w-lg p-5 shadow-2xl"
          >
            <h2 id="delete-list-title" className="text-lg font-semibold">
              {t("deleteList")}: {connection.name}
            </h2>
            <p className="mt-3 text-sm text-[var(--lb-danger)]">
              {t("deleteWarning")}
            </p>
            {error ? <p className="lb-alert-error mt-4">{error}</p> : null}
            <label className="lb-label mt-4">
              {t("deleteConfirmLabel")}: <strong>{connection.name}</strong>
              <input
                value={confirmation}
                onChange={(event) => setConfirmation(event.target.value)}
                className="lb-input"
                autoComplete="off"
              />
            </label>
            <div className="mt-5 flex flex-wrap justify-end gap-2">
              <button type="button" onClick={close} className="lb-btn">
                {t("cancel")}
              </button>
              <button
                type="button"
                onClick={() => void remove()}
                disabled={
                  busy || confirmation !== connection.name || !connection.name
                }
                className="lb-btn lb-btn-danger"
              >
                <Icon name="trash" className="size-4" />
                {busy ? t("deleting") : t("deleteForever")}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </>
  );
}
