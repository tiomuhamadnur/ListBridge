import { Navigate, Outlet } from "react-router-dom";
import { useAuth } from "./AuthProvider";
import { usePreferences } from "./PreferencesProvider";

export function RequireAuth() {
  const { user, isLoading } = useAuth();
  const { t } = usePreferences();
  if (isLoading) {
    return (
      <main className="lb-page flex items-center justify-center">
        {t("loading")}
      </main>
    );
  }
  if (!user) {
    return <Navigate to="/login" replace />;
  }
  return <Outlet />;
}
