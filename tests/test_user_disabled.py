from datetime import datetime, timedelta, timezone
from pathlib import Path
from uuid import uuid4

import pytest
import requests

from .api_client import admin_client, sdk
from .conftest import ProcessManager, WarpgateProcess
from .test_http_common import *  # noqa
from .util import wait_port


def _web_login(url: str, username: str, password: str) -> requests.Session:
    session = requests.Session()
    session.verify = False
    session.post(
        f"{url}/@warpgate/api/auth/login",
        json={"username": username, "password": password},
    )
    return session


def _logged_in_as(session: requests.Session, url: str) -> str | None:
    response = session.get(f"{url}/@warpgate/api/info")
    assert response.status_code == 200
    return response.json().get("username")


def _set_disabled(api, user, disabled: bool):
    return api.update_user(
        user.id,
        sdk.UserDataRequest(
            username=user.username,
            email="someone@example.com",
            disabled=disabled,
        ),
    )


class TestUserDisabled:
    def test_disabled_user_cannot_log_in(
        self,
        processes: ProcessManager,
        wg_c_ed25519_pubkey: Path,
        echo_server_port,
        timeout,
        shared_wg: WarpgateProcess,
    ):
        ssh_port = processes.start_ssh_server(
            trusted_keys=[wg_c_ed25519_pubkey.read_text()]
        )
        wait_port(ssh_port)

        url = f"https://localhost:{shared_wg.http_port}"
        with admin_client(url) as api:
            role = api.create_role(sdk.RoleDataRequest(name=f"role-{uuid4()}"))
            user = api.create_user(
                sdk.CreateUserRequest(
                    username=f"user-{uuid4()}", email="  someone@example.com "
                )
            )
            assert user.email == "someone@example.com"
            assert user.disabled is False
            api.create_password_credential(
                user.id, sdk.NewPasswordCredential(password="123")
            )
            api.add_user_role(user.id, role.id)
            ssh_target = api.create_target(
                sdk.TargetDataRequest(
                    name=f"ssh-{uuid4()}",
                    require_approval=False,
                    ticket_requests_disabled=False,
                    ticket_require_approval=False,
                    options=sdk.TargetOptions(
                        sdk.TargetOptionsTargetSSHOptions(
                            kind="Ssh",
                            allow_insecure_algos=False,
                            host="localhost",
                            port=ssh_port,
                            username="root",
                            auth=sdk.SSHTargetAuth(
                                sdk.SSHTargetAuthSshTargetPublicKeyAuth(
                                    kind="PublicKey"
                                )
                            ),
                        )
                    ),
                )
            )
            api.add_target_role(ssh_target.id, role.id)

        def ssh_works() -> bool:
            client = processes.start_ssh_client(
                f"{user.username}:{ssh_target.name}@localhost",
                "-p",
                str(shared_wg.ssh_port),
                "-i",
                "/dev/null",
                "-o",
                "PreferredAuthentications=password",
                "ls",
                "/bin/sh",
                password="123",
            )
            out = client.communicate(timeout=timeout)[0]
            return client.returncode == 0 and out == b"/bin/sh\n"

        # Enabled: web login, an API token and SSH all work.
        web = _web_login(url, user.username, "123")
        assert _logged_in_as(web, url) == user.username
        expiry = (datetime.now(timezone.utc) + timedelta(hours=1)).isoformat()
        token_resp = web.post(
            f"{url}/@warpgate/api/profile/api-tokens",
            json={"label": "t", "expiry": expiry},
        )
        token_resp.raise_for_status()
        token = token_resp.json()["secret"]
        token_session = requests.Session()
        token_session.verify = False
        token_session.headers["X-Warpgate-Token"] = token
        assert (
            token_session.get(f"{url}/@warpgate/api/profile/api-tokens").status_code
            == 200
        )
        assert ssh_works()

        with admin_client(url) as api:
            updated = _set_disabled(api, user, True)
            assert updated.disabled is True
            assert api.get_user(user.id).disabled is True

        # The existing browser session was ended...
        assert _logged_in_as(web, url) is None
        # ...a new web login fails...
        fresh = _web_login(url, user.username, "123")
        assert _logged_in_as(fresh, url) is None
        # ...the API token no longer authenticates...
        assert (
            token_session.get(f"{url}/@warpgate/api/profile/api-tokens").status_code
            == 401
        )
        # ...and neither does SSH.
        assert not ssh_works()

        # Re-enabling restores access with the same credentials and token.
        with admin_client(url) as api:
            assert _set_disabled(api, user, False).disabled is False

        assert _logged_in_as(_web_login(url, user.username, "123"), url) == (
            user.username
        )
        assert (
            token_session.get(f"{url}/@warpgate/api/profile/api-tokens").status_code
            == 200
        )
        assert ssh_works()

    def test_invalid_email_is_rejected(self, shared_wg: WarpgateProcess):
        url = f"https://localhost:{shared_wg.http_port}"
        with admin_client(url) as api:
            user = api.create_user(sdk.CreateUserRequest(username=f"user-{uuid4()}"))
            assert user.email is None
            with pytest.raises(sdk.ApiException) as e:
                api.update_user(
                    user.id,
                    sdk.UserDataRequest(username=user.username, email="not-an-email"),
                )
            assert e.value.status == 400
            # An empty email clears it.
            cleared = api.update_user(
                user.id, sdk.UserDataRequest(username=user.username, email="  ")
            )
            assert cleared.email is None
