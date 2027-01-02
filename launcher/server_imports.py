"""Standard-library modules that the bundled servers import at runtime.

PyInstaller analyses this launcher, not the server payload that ``runpy`` loads
from the bundle. Every module a server imports must therefore be visible in
this file. ``test_launcher_core.py`` fails when a server adds an import that is
missing here.
"""

import argparse
import array
import base64
import collections
import concurrent.futures
import contextlib
import copy
import ctypes
import dataclasses
import enum
import errno
import functools
import hashlib
import heapq
import importlib.util
import io
import itertools
import json
import logging
import math
import multiprocessing
import os
import pathlib
import pickle
import random
import re
import shutil
import socket
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import types
import typing
import uuid
import weakref
import xml.dom
import xml.etree.ElementTree
import zipfile
import zlib

SERVER_STDLIB_MODULES = (
    argparse.__name__,
    array.__name__,
    base64.__name__,
    collections.__name__,
    concurrent.futures.__name__,
    contextlib.__name__,
    copy.__name__,
    ctypes.__name__,
    dataclasses.__name__,
    enum.__name__,
    errno.__name__,
    functools.__name__,
    hashlib.__name__,
    heapq.__name__,
    importlib.util.__name__,
    io.__name__,
    itertools.__name__,
    json.__name__,
    logging.__name__,
    math.__name__,
    multiprocessing.__name__,
    os.__name__,
    pathlib.__name__,
    pickle.__name__,
    random.__name__,
    re.__name__,
    shutil.__name__,
    socket.__name__,
    socketserver.__name__,
    struct.__name__,
    subprocess.__name__,
    sys.__name__,
    tempfile.__name__,
    threading.__name__,
    time.__name__,
    traceback.__name__,
    types.__name__,
    typing.__name__,
    uuid.__name__,
    weakref.__name__,
    xml.dom.__name__,
    xml.etree.ElementTree.__name__,
    zipfile.__name__,
    zlib.__name__,
)
