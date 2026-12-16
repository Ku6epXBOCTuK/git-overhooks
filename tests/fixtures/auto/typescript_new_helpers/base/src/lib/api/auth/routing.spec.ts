const signedIn: AuthState = {
	mode: "required",
	session: { username: "alice" },
};

describe("authRedirect", () => {
	it("opens the app for a signed-in user", () => {
		expect(authRedirect(signedIn)).toBe("/app");
	});
});