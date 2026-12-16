import type { AuthState } from "$lib/api/auth/state";

export function sessionUsername(auth: AuthState): string | null {
	if (auth.mode !== "required" || auth.session === null) return null;
	return auth.session.username;
}

export function sessionRole(auth: AuthState): "admin" | "member" | null {
	if (auth.mode !== "required" || auth.session === null) return null;
	return auth.session.role;
}

export async function fetchAuthState(): Promise<AuthState> {
	return unwrap<AuthState>(await client.GET(apiPath("auth/state")));
}