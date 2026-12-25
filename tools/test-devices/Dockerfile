FROM python:3-slim
RUN pip install --no-cache-dir "cryptography>=43"
WORKDIR /app
COPY devices.py page.html midi.html ./
CMD ["python", "devices.py"]
