FROM python:3.12-slim
RUN apt-get update && apt-get install -y --no-install-recommends libgl1 libglib2.0-0 libxrender1 libxext6 && rm -rf /var/lib/apt/lists/*
RUN pip install --no-cache-dir "cadquery-ocp-novtk>=7.9,<8" "build123d>=0.11.1,<0.12" trimesh numpy
WORKDIR /work
