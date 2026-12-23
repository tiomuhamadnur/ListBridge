import { Route, Routes } from "react-router-dom";
import { AuthProvider } from "./AuthProvider";
import { Layout } from "./Layout";
import { PreferencesProvider } from "./PreferencesProvider";
import { RequireAuth } from "./RequireAuth";
import { ToastProvider } from "./ToastProvider";
import { Home } from "../routes/Home";
import { Login } from "../routes/Login";
import { Connections } from "../routes/Connections";
import { ConnectionDetail } from "../routes/ConnectionDetail";
import { ConnectionData } from "../routes/ConnectionData";
import { Schema } from "../routes/Schema";
import { Users } from "../routes/Users";
import { Settings } from "../routes/Settings";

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
                <Route path="/connections/:id" element={<ConnectionDetail />} />
                <Route
                  path="/connections/:id/data"
                  element={<ConnectionData />}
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
