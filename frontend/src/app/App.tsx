import { Route, Routes, useParams } from "react-router-dom";
import { AuthProvider } from "./AuthProvider";
import { Layout } from "./Layout";
import { PreferencesProvider } from "./PreferencesProvider";
import { RequireAuth } from "./RequireAuth";
import { ToastProvider } from "./ToastProvider";
import { Home } from "../routes/Home";
import { Login } from "../routes/Login";
import { Connections } from "../routes/Connections";
import { Logs } from "../routes/Logs";
import { ConnectionDetail } from "../routes/ConnectionDetail";
import { ConnectionData } from "../routes/ConnectionData";
import { Schema } from "../routes/Schema";
import { Users } from "../routes/Users";
import { Settings } from "../routes/Settings";

function ConnectionDetailRoute() {
  const { id } = useParams<{ id: string }>();
  return <ConnectionDetail key={id} />;
}

function ConnectionDataRoute() {
  const { id } = useParams<{ id: string }>();
  return <ConnectionData key={id} />;
}

export function App() {
  return (
    <PreferencesProvider>
      <ToastProvider>
        <AuthProvider>
          <Routes>
            <Route path="/login" element={<Login />} />
            <Route element={<RequireAuth />}>
              <Route element={<Layout />}>
                <Route path="/" element={<Home />} />
                <Route path="/connections" element={<Connections />} />
                <Route path="/logs" element={<Logs />} />
                <Route
                  path="/connections/:id"
                  element={<ConnectionDetailRoute />}
                />
                <Route
                  path="/connections/:id/data"
                  element={<ConnectionDataRoute />}
                />
                <Route path="/schema" element={<Schema />} />
                <Route path="/admin/users" element={<Users />} />
                <Route path="/settings" element={<Settings />} />
              </Route>
            </Route>
          </Routes>
        </AuthProvider>
      </ToastProvider>
    </PreferencesProvider>
  );
}
