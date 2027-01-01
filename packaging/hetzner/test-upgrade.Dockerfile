# A box to run test-upgrade.sh on from a Mac: Ubuntu with systemd and a Docker of its own.
#
#     docker build -t parcad-box -f packaging/hetzner/test-upgrade.Dockerfile packaging/hetzner
#     docker run -d --name parcad-box --privileged --cgroupns=host -v /var/lib/docker -v /var/lib/containerd \
#         -v "$PWD/packaging:/kit:ro" parcad-box
#     docker exec parcad-box /kit/hetzner/test-upgrade.sh 0.0.76 0.0.77; docker rm -fv parcad-box
FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends systemd systemd-sysv dbus ca-certificates curl jq perl procps \
 && install -m 0755 -d /etc/apt/keyrings \
 && curl -fsSL https://download.docker.com/linux/ubuntu/gpg -o /etc/apt/keyrings/docker.asc \
 && echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/ubuntu noble stable" \
      > /etc/apt/sources.list.d/docker.list \
 && apt-get update && apt-get install -y --no-install-recommends docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin \
 && rm -rf /var/lib/apt/lists/* && systemctl enable docker
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
