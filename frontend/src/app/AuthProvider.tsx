import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  type ReactNode,
} from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  fetchMe,
  loginRequest,
  logoutRequest,
  type MeResponse,
} from "../lib/auth";

interface AuthContextValue {
  user: MeResponse | null;
  csrfToken: string | null;
  isLoading: boolean;
  login: (email: string, password: string) => Promise<void>;
  logout: () => Promise<void>;
}

interface LoginVariables {
  email: string;
  password: string;
}

const AuthContext = createContext<AuthContextValue | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const queryClient = useQueryClient();
  const me = useQuery({
    queryKey: ["auth", "me"],
    queryFn: fetchMe,
    retry: false,
    staleTime: 60_000,
  });

  const loginMutation = useMutation({
    onMutate: async () => {
      await queryClient.cancelQueries();
    },
    mutationFn: async ({ email, password }: LoginVariables) => {
      await loginRequest(email, password);
      const authenticatedUser = await fetchMe();
      if (!authenticatedUser) {
        throw new Error("session_not_created");
      }
      return authenticatedUser;
    },
    onSuccess: (authenticatedUser) => {
      queryClient.clear();
      queryClient.setQueryData(["auth", "me"], authenticatedUser);
    },
  });

  const logoutMutation = useMutation({
    mutationFn: (csrfToken: string | null) => logoutRequest(csrfToken),
    onSuccess: () => {
      queryClient.clear();
      queryClient.setQueryData<MeResponse | null>(["auth", "me"], null);
    },
  });

  useEffect(() => {
    const handleUnauthorized = () => {
      void queryClient.cancelQueries();
      queryClient.clear();
      queryClient.setQueryData<MeResponse | null>(["auth", "me"], null);
    };
    window.addEventListener("listbridge:unauthorized", handleUnauthorized);
    return () =>
      window.removeEventListener("listbridge:unauthorized", handleUnauthorized);
  }, [queryClient]);

  const value = useMemo<AuthContextValue>(
    () => ({
      user: me.data ?? null,
      csrfToken: me.data?.csrf_token ?? null,
      isLoading: me.isPending,
      login: async (email, password) => {
        await loginMutation.mutateAsync({ email, password });
      },
      logout: () => logoutMutation.mutateAsync(me.data?.csrf_token ?? null),
    }),
    [me.data, me.isPending, loginMutation, logoutMutation],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthContextValue {
  const value = useContext(AuthContext);
  if (!value) {
    throw new Error("useAuth must be used inside AuthProvider");
  }
  return value;
}
