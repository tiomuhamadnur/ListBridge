import { Route, Routes } from "react-router-dom";
import { AuthProvider } from "./AuthProvider";
import { RequireAuth } from "./RequireAuth";
import { Home } from "../routes/Home";
import { Login } from "../routes/Login";
import { Schema } from "../routes/Schema";

export function App() {
  return (
    <AuthProvider>
      <Routes>
        <Route path="/login" element={<Login />} />
        <Route element={<RequireAuth />}>
          <Route path="/" element={<Home />} />
          <Route path="/schema" element={<Schema />} />
        </Route>
      </Routes>
    </AuthProvider>
  );
}
