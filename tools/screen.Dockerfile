# The toolchain with a screen that only exists in memory: an X server and a
# software Vulkan driver, to look at the interface on Linux without a desktop.
# Built by scripts/linux-screen.sh, which names so the image of tools/dev.Dockerfile
# it has just built on this computer.
FROM sgkterm-dev:local

# Only the packages are added as root.
USER root
RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        fonts-dejavu-core imagemagick mesa-vulkan-drivers xauth xdotool xvfb \
    && rm -rf /var/lib/apt/lists/*
USER dev
